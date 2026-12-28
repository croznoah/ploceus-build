//! What was solved, written for CalculiX, and our answer beside it: `scripts/against-calculix` has
//! it solved again there and compares the two. Only where `PLOCEUS_SIM_WRITE` names a folder.
//!
//! (The same mesh, supports and forces at the nodes: what differs is all that comes after. Not
//! written: supports that only push, sheets of one layer, printed parts that are not solid, and what
//! is softened or grown by heat.)

use crate::fea::{Model, QuadMesh};
use std::fmt::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

// (Two factors, exactly: asked for one to a thousandth, it may pass over the lowest.)

/// A name for all that comes of one solve (none: nothing is written).
pub(crate) fn begin(what: &str) -> Option<PathBuf> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = PathBuf::from(std::env::var_os("PLOCEUS_SIM_WRITE")?);
    Some(dir.join(format!("{what}-{:04}", NEXT.fetch_add(1, Ordering::Relaxed))))
}

pub(crate) enum Asked<'a> {
    /// How far it moves, and the stress at each element's four points.
    Static(&'a [f64], &'a [[[f64; 6]; 4]]),
    /// How many times the loads buckle it (at least so many: `true`).
    Buckling(f64, bool),
    /// Its slowest ways to ring (Hz), of a material this dense (kg/m3).
    Ringing(&'a [f64], f64),
}

pub(crate) fn write(to: Option<&PathBuf>, model: &Model, asked: Asked) {
    let Some(to) = to else { return };
    let mesh = &model.mesh;
    if !plain(model) {
        return;
    }
    let mut o = String::from("*NODE, NSET=ALL\n");
    solids(&mut o, mesh, 0, 0, "ALL");
    let density = if let Asked::Ringing(_, kg) = asked { Some(kg) } else { None };
    material(&mut o, &model.d, "ALL", density);
    held(&mut o, &model.proj, 0);
    let forces = |o: &mut String| {
        o.push_str("*CLOAD\n");
        for (i, v) in model.f_full.iter().enumerate().filter(|(_, v)| **v != 0.0) {
            let _ = writeln!(o, "{}, {}, {v:.10e}", i / 3 + 1, i % 3 + 1);
        }
    };
    let mut ours = String::new();
    match asked {
        Asked::Static(u, stress) => {
            o.push_str("*STEP\n*STATIC\n");
            forces(&mut o);
            o.push_str("*NODE PRINT, NSET=ALL\nU\n*EL PRINT, ELSET=ALL\nS\n");
            told(&mut ours, u, stress);
        }
        Asked::Buckling(factor, least) => {
            o.push_str("*STEP\n*BUCKLE\n2, 1e-8, , 5000\n");
            forces(&mut o);
            let _ = writeln!(ours, "{} {factor:.10e}", if least { "least" } else { "factor" });
        }
        Asked::Ringing(hz, _) => {
            let _ = writeln!(o, "*STEP\n*FREQUENCY\n{}", hz.len().max(1));
            hz.iter().for_each(|f| { let _ = writeln!(ours, "hz {f:.10e}"); });
        }
    }
    o.push_str("*END STEP\n");
    let _ = std::fs::write(to.with_extension("inp"), o);
    let _ = std::fs::write(to.with_extension("ours"), ours);
}

fn plain(model: &Model) -> bool {
    let mesh = &model.mesh;
    model.springs.is_empty() && mesh.through.is_empty() && mesh.printed.is_none() && mesh.scale.is_empty() && mesh.grown.is_empty()
}

/// Parts glued where they are within `reach` of each other (the first of each pair the finer).
/// `u`: how far every node of all of them moves; `buckles` as in [`Asked::Buckling`].
pub(crate) fn write_joined(to: Option<&PathBuf>, models: &[&Model], glued: &[(usize, usize)], reach: f64, u: &[f64], buckles: Option<(f64, bool)>) {
    let Some(to) = to.filter(|_| models.iter().all(|m| plain(m))) else { return };
    let (mut o, mut rest, mut forces) = (String::new(), String::new(), String::from("*CLOAD\n"));
    let (mut ours, mut stresses) = (String::new(), Vec::new());
    let (mut node, mut element) = (0, 0);
    for (i, m) in models.iter().enumerate() {
        let _ = writeln!(o, "*NODE, NSET=ALL");
        solids(&mut o, &m.mesh, node, element, &format!("P{i}"));
        material(&mut rest, &m.d, &format!("P{i}"), None);
        held(&mut rest, &m.proj, node);
        // Its outside, by the elements' own sides.
        let outside: std::collections::HashSet<[u32; 3]> = m.mesh.boundary.iter().map(|f| sorted([f.v[0], f.v[1], f.v[2]])).collect();
        let _ = writeln!(rest, "*SURFACE, NAME=S{i}, TYPE=ELEMENT");
        for (e, t) in m.mesh.tets.iter().enumerate() {
            for (k, s) in [[0, 1, 2], [0, 3, 1], [1, 3, 2], [2, 3, 0]].iter().enumerate() {
                if outside.contains(&sorted(s.map(|v| t[v]))) {
                    let _ = writeln!(rest, "{}, S{}", element + e + 1, k + 1);
                }
            }
        }
        for (k, v) in m.f_full.iter().enumerate().filter(|(_, v)| **v != 0.0) {
            let _ = writeln!(forces, "{}, {}, {v:.10e}", node + k / 3 + 1, k % 3 + 1);
        }
        let own: Vec<_> = u[3 * node..3 * (node + m.mesh.nodes.len())].chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        stresses.extend(crate::fea::element_stresses(&m.mesh, &m.d, &own, m.threads));
        node += m.mesh.nodes.len();
        element += m.mesh.tets.len();
    }
    o += &rest;
    for (k, (a, b)) in glued.iter().enumerate() {
        let _ = writeln!(o, "*TIE, NAME=T{k}, ADJUST=NO, POSITION TOLERANCE={reach:.10e}\nS{a}, S{b}");
    }
    let _ = write!(o, "*STEP\n*STATIC\n{forces}*NODE PRINT, NSET=ALL\nU\n");
    (0..models.len()).for_each(|i| { let _ = writeln!(o, "*EL PRINT, ELSET=P{i}\nS"); });
    o.push_str("*END STEP\n");
    told(&mut ours, u, &stresses);
    if let Some((factor, least)) = buckles {
        let _ = write!(o, "*STEP\n*BUCKLE\n2, 1e-8, , 5000\n{forces}*END STEP\n");
        let _ = writeln!(ours, "{} {factor:.10e}", if least { "least" } else { "factor" });
    }
    let _ = std::fs::write(to.with_extension("inp"), o);
    let _ = std::fs::write(to.with_extension("ours"), ours);
}

/// Two parts that press on each other or are glued: the corners of each one's faces that meet (nodes
/// numbered on), how firmly (N/mm3) and their friction (none: glued).
pub(crate) struct Meets {
    pub faces: [std::collections::BTreeSet<[u32; 3]>; 2],
    pub firm: f64,
    pub friction: Option<f64>,
}

/// Parts that press on each other, solved there for what touches and what slides. What the screws pull
/// with is given, as found here: first as they are tightened (`tight`), then with the loads on (`rods`),
/// each a force at a node. `shut` presses what meets together, as much on one part as on the other: with
/// that it starts, and lets go of it as the screws are tight (from parts that only just touch it does not
/// find the way to an answer).
pub(crate) fn write_pressed(to: Option<&PathBuf>, models: &[&Model], meets: &[Meets], shut: &[(u32, [f64; 3])], tight: &[(u32, [f64; 3])], rods: &[(u32, [f64; 3])], u: &[f64]) {
    let Some(to) = to.filter(|_| models.iter().all(|m| plain(m))) else { return };
    let (mut o, mut rest, mut forces) = (String::new(), String::new(), String::new());
    let (mut ours, mut stresses) = (String::new(), Vec::new());
    let (mut node, mut element) = (0, 0);
    let mut sides = vec![[String::new(), String::new()]; meets.len()];
    let of: std::collections::HashMap<[u32; 3], (usize, usize)> = meets.iter().enumerate().flat_map(|(j, m)| (0..2).flat_map(move |s| m.faces[s].iter().map(move |f| (*f, (j, s))))).collect();
    for (i, m) in models.iter().enumerate() {
        let _ = writeln!(o, "*NODE, NSET=ALL");
        solids(&mut o, &m.mesh, node, element, &format!("P{i}"));
        material(&mut rest, &m.d, &format!("P{i}"), None);
        held(&mut rest, &m.proj, node);
        for (e, t) in m.mesh.tets.iter().enumerate() {
            for (k, s) in [[0, 1, 2], [0, 3, 1], [1, 3, 2], [2, 3, 0]].iter().enumerate() {
                if let Some(&(j, side)) = of.get(&sorted(s.map(|v| node as u32 + t[v]))) {
                    let _ = writeln!(sides[j][side], "{}, S{}", element + e + 1, k + 1);
                }
            }
        }
        for (k, v) in m.f_full.iter().enumerate().filter(|(_, v)| **v != 0.0) {
            let _ = writeln!(forces, "{}, {}, {v:.10e}", node + k / 3 + 1, k % 3 + 1);
        }
        let own: Vec<_> = u[3 * node..3 * (node + m.mesh.nodes.len())].chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
        stresses.extend(crate::fea::element_stresses(&m.mesh, &m.d, &own, m.threads));
        node += m.mesh.nodes.len();
        element += m.mesh.tets.len();
    }
    o += &rest;
    for (j, (m, [a, b])) in meets.iter().zip(&sides).enumerate() {
        let _ = write!(o, "*SURFACE, NAME=A{j}, TYPE=ELEMENT\n{a}*SURFACE, NAME=B{j}, TYPE=ELEMENT\n{b}");
        let _ = match m.friction {
            None => writeln!(o, "*TIE, NAME=T{j}, ADJUST=NO, POSITION TOLERANCE=0.3\nA{j}, B{j}"),
            // (How hard it sticks is always told: without that, CalculiX 2.24 leaves friction out and says nothing.)
            Some(f) => writeln!(o, "*SURFACE INTERACTION, NAME=I{j}\n*SURFACE BEHAVIOR, PRESSURE-OVERCLOSURE=LINEAR\n{k:.6e}\n*FRICTION\n{f}, {:.6e}\n*CONTACT PAIR, INTERACTION=I{j}, TYPE=SURFACE TO SURFACE\nA{j}, B{j}", f * m.firm, k = m.firm),
        };
    }
    let by = |all: &[(u32, [f64; 3])]| {
        let mut o = String::new();
        // (Forces at one node are added up there only within one list.)
        let mut sum: std::collections::BTreeMap<(u32, usize), f64> = Default::default();
        all.iter().for_each(|(v, f)| (0..3).for_each(|k| *sum.entry((*v, k)).or_default() += f[k]));
        sum.iter().filter(|x| *x.1 != 0.0).for_each(|((v, k), f)| { let _ = writeln!(o, "{}, {}, {f:.10e}", v + 1, k + 1); });
        o
    };
    // (Not quite all of it: at the very edge of letting go it finds no answer either.)
    let left: Vec<(u32, [f64; 3])> = shut.iter().filter(|_| !tight.is_empty()).map(|(v, f)| (*v, f.map(|x| 0.002 * x))).collect();
    if !tight.is_empty() {
        for f in [[shut, tight].concat(), [&left[..], tight].concat()] {
            let _ = write!(o, "*STEP, INC=200\n*STATIC\n0.25, 1., 1e-3, 0.5\n*CLOAD, OP=NEW\n{}*NODE PRINT, NSET=ALL, FREQUENCY=1000\nU\n*END STEP\n", by(&f));
        }
    }
    let mut last = by(&[&left[..], rods].concat());
    last += &forces;
    let _ = write!(o, "*STEP, INC=200\n*STATIC\n0.25, 1., 1e-3, 0.5\n*CLOAD, OP=NEW\n{last}*NODE PRINT, NSET=ALL, FREQUENCY=1000\nU\n");
    (0..models.len()).for_each(|i| { let _ = writeln!(o, "*EL PRINT, ELSET=P{i}, FREQUENCY=1000\nS"); });
    o.push_str("*END STEP\n");
    told(&mut ours, u, &stresses);
    let _ = std::fs::write(to.with_extension("inp"), o);
    let _ = std::fs::write(to.with_extension("ours"), ours);
}

pub(crate) fn sorted(mut f: [u32; 3]) -> [u32; 3] {
    f.sort_unstable();
    f
}

/// Our answer: `u` a node, `s` a point of an element (xx yy zz xy xz yz, as CalculiX has them).
pub(crate) fn told(o: &mut String, u: &[f64], stress: &[[[f64; 6]; 4]]) {
    u.chunks_exact(3).for_each(|u| { let _ = writeln!(o, "u {:.10e} {:.10e} {:.10e}", u[0], u[1], u[2]); });
    stress.iter().flatten().for_each(|s| { let _ = writeln!(o, "s {:.10e} {:.10e} {:.10e} {:.10e} {:.10e} {:.10e}", s[0], s[1], s[2], s[5], s[4], s[3]); });
}

/// The nodes (into the `*NODE` begun) and elements of a mesh, numbered on from others.
pub(crate) fn solids(o: &mut String, mesh: &QuadMesh, node: usize, element: usize, set: &str) {
    for (i, p) in mesh.nodes.iter().enumerate() {
        let _ = writeln!(o, "{}, {:.12e}, {:.12e}, {:.12e}", node + i + 1, p[0], p[1], p[2]);
    }
    let _ = writeln!(o, "*ELEMENT, TYPE=C3D10, ELSET={set}");
    for (e, t) in mesh.tets.iter().enumerate() {
        let _ = write!(o, "{}", element + e + 1);
        t.iter().for_each(|v| { let _ = write!(o, ", {}", node + *v as usize + 1); });
        o.push('\n');
    }
}

pub(crate) fn material(o: &mut String, d: &[[f64; 6]; 6], set: &str, density: Option<f64>) {
    // (11 22 33 12 13 23, the upper triangle by its columns.)
    const AS: [usize; 6] = [0, 1, 2, 5, 4, 3];
    let all: Vec<String> = (0..6).flat_map(|c| (0..=c).map(move |r| (r, c))).map(|(r, c)| format!("{:.10e}", d[AS[r]][AS[c]])).collect();
    let _ = writeln!(o, "*MATERIAL, NAME=M{set}\n*ELASTIC, TYPE=ANISO");
    // (Eight to a line, as it reads them.)
    all.chunks(8).for_each(|l| { let _ = writeln!(o, "{}{}", l.join(", "), if l.len() == 8 { "," } else { "" }); });
    if let Some(kg) = density {
        let _ = writeln!(o, "*DENSITY\n{:.10e}", 1e-12 * kg);
    }
    let _ = writeln!(o, "*SOLID SECTION, ELSET={set}, MATERIAL=M{set}");
}

/// What each node cannot do: all that its projector leaves out.
pub(crate) fn held(o: &mut String, proj: &[[f64; 9]], node: usize) {
    let mut ties = String::new();
    o.push_str("*BOUNDARY\n");
    for (i, p) in proj.iter().enumerate() {
        // The rows of 1 - P, reduced until each has a direction of its own.
        let mut m: [[f64; 3]; 3] = std::array::from_fn(|a| std::array::from_fn(|b| if a == b { 1.0 } else { 0.0 } - p[3 * a + b]));
        let mut own = [None; 3];
        for r in 0..3 {
            let Some((a, b)) = (r..3).flat_map(|a| (0..3).map(move |b| (a, b))).max_by(|x, y| m[x.0][x.1].abs().total_cmp(&m[y.0][y.1].abs())).filter(|x| m[x.0][x.1].abs() > 1e-9) else { break };
            m.swap(r, a);
            let by = m[r][b];
            m[r].iter_mut().for_each(|v| *v /= by);
            for q in (0..3).filter(|&q| q != r) {
                let by = m[q][b];
                (0..3).for_each(|k| m[q][k] -= by * m[r][k]);
            }
            own[r] = Some(b);
        }
        for (row, b) in m.iter().zip(own).filter_map(|(r, b)| b.map(|b| (r, b))) {
            let others: Vec<usize> = (0..3).filter(|&k| k != b && row[k].abs() > 1e-9).collect();
            if others.is_empty() {
                let _ = writeln!(o, "{}, {}", node + i + 1, b + 1);
            } else {
                let _ = write!(ties, "*EQUATION\n{}\n{n}, {}, 1.", others.len() + 1, b + 1, n = node + i + 1);
                others.iter().for_each(|&k| { let _ = write!(ties, ", {}, {}, {:.12e}", node + i + 1, k + 1, row[k]); });
                ties.push('\n');
            }
        }
    }
    o.push_str(&ties);
}

/// What a part comes to when this program's own way of judging reads a solution that is not its own: of a
/// mesh made elsewhere and solved elsewhere (`PLOCEUS_SIM_READ`: a folder of `*.sol`, each for the loads that
/// add up to what its first line says). Told beside `ours`, what it is judged by and how far it moves.
///
/// (At a sharp edge stress has no finite value and what counts is a rule: only read by the same rule do
/// two solutions compare.) Lines: `p` the loads' sum, `n` a node and how far it moves, corners first, `t` ten
/// nodes of an element, counted from nought.
pub(crate) fn judge_theirs(problem: &crate::fea::FeaProblem, judge: &crate::judge::Judge, applied: crate::tetmesh::P3, ours: (crate::fea::Peak, f64)) {
    use crate::fea::{self, Face6};
    use crate::tetmesh::{add, closest_on_tri, cross, dist, dot3, norm, scale, sub, unit};
    let Some(files) = std::env::var_os("PLOCEUS_SIM_READ").and_then(|d| std::fs::read_dir(d).ok()) else { return };
    let mut files: Vec<PathBuf> = files.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "sol")).collect();
    files.sort();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let (mut push, mut nodes, mut u, mut tets) = ([0.0; 3], Vec::new(), Vec::new(), Vec::<[u32; 10]>::new());
        for l in text.lines() {
            let v: Vec<f64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            match (l.as_bytes().first(), v.len()) {
                (Some(b'p'), 3) => push = [v[0], v[1], v[2]],
                (Some(b'n'), 6) => { nodes.push([v[0], v[1], v[2]]); u.push([v[3], v[4], v[5]]); }
                (Some(b't'), 10) => tets.push(std::array::from_fn(|k| v[k] as u32)),
                _ => {}
            }
        }
        if tets.is_empty() || dist(push, applied) > 1e-3 * norm(applied).max(1.0) {
            continue;
        }
        // (Of several parts, the one that is where this one is.)
        let ((lo, hi), (a, b)) = (fea::bbox(&problem.vertices), fea::bbox(&nodes));
        if dist(lo, a).max(dist(hi, b)) > 0.01 * dist(lo, hi) {
            continue;
        }
        // Its outside: the sides only one element has, each on the nearest of the part's facets that faces as it does.
        const SIDES: [([usize; 3], [usize; 3], usize); 4] = [([0, 1, 2], [4, 5, 6], 3), ([0, 1, 3], [4, 8, 7], 2), ([1, 2, 3], [5, 9, 8], 0), ([0, 2, 3], [6, 9, 7], 1)];
        let mut sides: std::collections::BTreeMap<[u32; 3], (usize, usize, bool)> = Default::default();
        for (e, t) in tets.iter().enumerate() {
            for (k, (c, _, _)) in SIDES.iter().enumerate() {
                sides.entry(sorted(c.map(|v| t[v]))).and_modify(|s| s.2 = false).or_insert((e, k, true));
            }
        }
        let facets: Vec<_> = problem.triangles.iter().map(|t| { let c = t.map(|i| problem.vertices[i as usize]); (c, unit(cross(sub(c[1], c[0]), sub(c[2], c[0])))) }).collect();
        let sides: Vec<_> = sides.into_values().filter(|s| s.2).collect();
        let boundary = crate::pool::runs(sides.len(), 64, |i| {
            let (e, k, _) = sides[i];
            let (c, m, off) = SIDES[k];
            let (t, mut c, mut m) = (&tets[e], c, m);
            let at = |v: usize| nodes[t[v] as usize];
            let out = |c: [usize; 3]| unit(cross(sub(at(c[1]), at(c[0])), sub(at(c[2]), at(c[0]))));
            if dot3(out(c), sub(at(off), at(c[0]))) > 0.0 {
                c.swap(1, 2);
                m.swap(0, 2);
            }
            let (n, mid) = (out(c), scale(add(add(at(c[0]), at(c[1])), at(c[2])), 1.0 / 3.0));
            let near = |f: &([[f64; 3]; 3], [f64; 3])| dist(mid, closest_on_tri(mid, f.0[0], f.0[1], f.0[2])) + if dot3(n, f.1) > 0.7 { 0.0 } else { 1e3 };
            let on = (0..facets.len()).min_by(|&a, &b| near(&facets[a]).total_cmp(&near(&facets[b]))).unwrap_or(0);
            Face6 { v: [t[c[0]], t[c[1]], t[c[2]], t[m[0]], t[m[1]], t[m[2]]], source_tri: on as u32 }
        });
        let corners = tets.iter().flat_map(|t| t[..4].iter()).max().map_or(0, |v| *v as usize + 1);
        let curved = vec![true; tets.len()];
        let mesh = QuadMesh { nodes, tets, boundary, corners, curved, printed: None, scale: Vec::new(), grown: Vec::new(), through: Vec::new() };
        let es = fea::element_stresses(&mesh, &problem.material.stiffness(), &u, 4);
        let got = fea::Figures::read(judge, problem, &mesh, &fea::recover(&mesh, &es).stress, &es).vm;
        let far = u.iter().map(|u| norm(*u)).fold(0.0, f64::max);
        let off = |a: f64, b: f64| 100.0 * (a / b.max(1e-300) - 1.0);
        let place = |p: crate::fea::Peak| p.at.map(|x| (x * 10.0).round() / 10.0);
        eprintln!(
            "  {}: moves {:.4} mm, {far:.4} there ({:+.2}%); judged by {:.4} MPa at {:?}, {:.4} there at {:?} ({:+.2}%, by {:?}), as deep as {:?}; highest {:.4} at {:?}",
            file.file_stem().unwrap_or_default().to_string_lossy(), ours.1, off(ours.1, far), ours.0.value, place(ours.0), got.peak.value, place(got.peak), off(ours.0.value, got.peak.value), got.spike, got.wall, got.raw.value, place(got.raw)
        );
    }
}
