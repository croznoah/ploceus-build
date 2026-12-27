//! What the design takes to make: its parts by how each is made, what it buys, the printed ones on
//! their beds, and the parts in the order the guide puts them together. Worked out off the UI
//! thread, once for a build.

use std::collections::HashMap;
use std::sync::Arc;

use egui::Color32;
use glam::{Mat3, Vec3, vec3};
use ploceus_eval::guide::{self, Guide, Item};
use ploceus_eval::material::Made;
use ploceus_eval::printing::layout;
use ploceus_eval::printing::pose::Rot;

use crate::american::american;
use crate::hardware::Row;
use crate::hardware::shelf::{self, Load};
use crate::icons;
use crate::model_view::menu::pretty;
use crate::real::{Build, Face, Part, intern};

/// A group of the plan: the parts made one way, or what is bought.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Way {
    Printed,
    Cut,
    Bent,
    Machined,
    Moulded,
    Cast,
    Hardware,
}

impl Way {
    pub const ALL: [Way; 7] = [Way::Printed, Way::Cut, Way::Bent, Way::Machined, Way::Moulded, Way::Cast, Way::Hardware];

    pub fn of(m: Made) -> Way {
        match m {
            Made::Printed => Way::Printed,
            Made::Cut => Way::Cut,
            Made::Sheet => Way::Bent,
            Made::Machined => Way::Machined,
            Made::Moulded => Way::Moulded,
            Made::Cast => Way::Cast,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Way::Printed => "3D printed",
            Way::Cut => "Sheet cut",
            Way::Bent => "Sheet bent",
            Way::Machined => "Machined",
            Way::Moulded => "Molded",
            Way::Cast => "Cast",
            Way::Hardware => "Hardware",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Way::Printed => icons::PRINTER,
            Way::Cut => icons::SHEET_CUT,
            Way::Bent => icons::SHEET_BENT,
            Way::Machined => icons::MILL,
            Way::Moulded => icons::MOULD,
            Way::Cast => icons::PACKAGE,
            Way::Hardware => icons::SCREW,
        }
    }
    /// The files it is exported as.
    pub fn files(self) -> &'static str {
        match self {
            Way::Printed => "3MF / STL",
            Way::Cut | Way::Bent => "DXF + STEP",
            Way::Machined => "STEP + drawing",
            Way::Moulded | Way::Cast => "STEP",
            Way::Hardware => "CSV",
        }
    }
    /// `assembly:machined` in a screenshot scene.
    pub fn named(word: &str) -> Option<Way> {
        Some(match word {
            "printed" => Way::Printed,
            "cut" => Way::Cut,
            "bent" => Way::Bent,
            "machined" => Way::Machined,
            "moulded" | "molded" => Way::Moulded,
            "cast" => Way::Cast,
            "hardware" => Way::Hardware,
            _ => return None,
        })
    }
}

/// What is said of a part the design gives no material.
pub const NO_MATERIAL: &str = "No material";

/// Parts that are the same, or one thing to buy.
pub struct Lot {
    pub name: String,
    pub qty: u32,
    /// The made ones, as the design names them.
    pub parts: Vec<&'static str>,
    /// What it is made of (for a bought thing: its size).
    pub material: String,
    /// How thick its sheet is.
    pub thick: Option<String>,
    pub color: Option<Color32>,
    pub size: Vec3,
    /// A bought thing.
    pub row: Option<Row>,
}

impl Lot {
    /// "Birch plywood · 5 mm".
    pub fn stock(&self) -> String {
        match &self.thick {
            Some(t) => format!("{} · {t}", self.material),
            None => self.material.clone(),
        }
    }
    /// The same from build to build.
    pub fn id(&self) -> &'static str {
        self.row.as_ref().map_or_else(|| self.parts[0], |r| r.key)
    }
}

pub struct Group {
    pub way: Way,
    pub lots: Vec<Lot>,
}

impl Group {
    pub fn count(&self) -> u32 {
        self.lots.iter().map(|l| l.qty).sum()
    }
    /// Its materials, or for what is bought the kinds of things, once each.
    pub fn stocks(&self) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        for l in &self.lots {
            let s = match &l.row {
                Some(r) => kind_word(&r.kind),
                None => l.material.clone(),
            };
            if !out.contains(&s) {
                out.push(s);
            }
        }
        out
    }
}

/// The word over things of a kind.
fn kind_word(kind: &str) -> String {
    match kind {
        "screw" | "nut" | "washer" | "bolt" | "rivet" => "Fasteners".into(),
        "insert" => "Inserts".into(),
        "" => "Other".into(),
        k => pretty(k),
    }
}

pub struct Plan {
    pub groups: Vec<Group>,
    pub guide: Guide,
    /// The parts by what they are in the guide.
    pub names: Vec<&'static str>,
}

impl Plan {
    /// Whether there is anything to put together.
    pub fn guided(&self) -> bool {
        self.guide.stages.len() > 1 || self.guide.stages.iter().any(|s| s.pieces.len() > 1)
    }

    pub fn group(&self, w: Way) -> Option<&Group> {
        self.groups.iter().find(|g| g.way == w)
    }
    /// The lot a thing in the guide is one of (none: a part only there for reference).
    pub fn lot(&self, it: Item) -> Option<(Way, &Lot)> {
        let bought = |line: usize, nut: bool| self.group(Way::Hardware)?.lots.iter().find(|l| l.row.as_ref().is_some_and(|r| r.nut == nut && r.lines.contains(&line))).map(|l| (Way::Hardware, l));
        match it {
            Item::Bought(l, _) => bought(l, false),
            Item::Nut(l, _) => bought(l, true),
            Item::Part(i) => {
                let n = self.names[i];
                self.groups.iter().find_map(|g| {
                    let l = g.lots.iter().find(|l| l.parts.contains(&n) || l.row.as_ref().is_some_and(|r| r.parts.contains(&n)))?;
                    Some((g.way, l))
                })
            }
        }
    }
}

/// The parts of a design that are the same, by what to call them: "Peg" for `peg_1` to `peg_5`.
pub fn lots(model: &ploceus_eval::Model) -> Vec<(String, Vec<&'static str>)> {
    let like = guide::alike(&model.parts);
    let mut stems: HashMap<String, usize> = HashMap::new();
    for (_, p) in model.parts.iter().enumerate().filter(|(i, _)| like[*i] == *i) {
        *stems.entry(guide::stem(&p.name)).or_default() += 1;
    }
    let of = |k: usize| like.iter().enumerate().filter(|(_, l)| **l == k).map(|(i, _)| intern(&model.parts[i].name)).collect::<Vec<_>>();
    model
        .parts
        .iter()
        .enumerate()
        .filter(|(i, _)| like[*i] == *i)
        .map(|(i, p)| {
            let (all, stem) = (of(i), guide::stem(&p.name));
            // (One by itself, or one of two things the stem would name alike, keeps its own name.)
            (pretty(if all.len() > 1 && stems[&stem] == 1 { &stem } else { &p.name }), all)
        })
        .collect()
}

/// How long the guide may look for a way in for what will not come apart.
const GUIDE_MS: f64 = 2500.0;

pub fn make(b: &Build) -> Option<Plan> {
    let model = b.model.as_ref()?;
    let like = guide::alike(&model.parts);
    let mut groups: Vec<Group> = Way::ALL.iter().map(|&way| Group { way, lots: vec![] }).collect();
    let mut at: HashMap<usize, (usize, usize)> = HashMap::new();
    // (Named without what tells it from its like, but where that would name two things the same.)
    let mut stems: HashMap<String, usize> = HashMap::new();
    for (i, pm) in model.parts.iter().enumerate().filter(|(i, _)| like[*i] == *i) {
        if b.part(&pm.name).is_some_and(|p| p.ours) {
            *stems.entry(guide::stem(&pm.name)).or_default() += 1;
            let _ = i;
        }
    }
    for (i, pm) in model.parts.iter().enumerate() {
        let Some(p) = b.part(&pm.name).filter(|p| p.ours) else { continue };
        if let Some(&(g, l)) = at.get(&like[i]) {
            let lot: &mut Lot = &mut groups[g].lots[l];
            lot.qty += 1;
            lot.parts.push(p.name);
            continue;
        }
        let way = p.of.map_or(Way::Printed, |o| Way::of(o.made));
        let g = Way::ALL.iter().position(|w| *w == way).unwrap();
        let flat = b.makings.iter().find(|m| m.part == pm.name).and_then(|m| m.flat.as_ref()?.as_ref().ok());
        let stem = guide::stem(&pm.name);
        at.insert(i, (g, groups[g].lots.len()));
        groups[g].lots.push(Lot {
            name: pretty(if stems.get(&stem) == Some(&1) { &stem } else { &pm.name }),
            qty: 1,
            parts: vec![p.name],
            material: p.of.map(|o| american(o.row.name).into_owned()).or_else(|| p.material.clone()).unwrap_or_else(|| NO_MATERIAL.into()),
            thick: flat.map(|f| format!("{} mm", num(f.t))),
            color: p.color,
            size: p.hi - p.lo,
            row: None,
        });
    }
    let hw = groups.last_mut().unwrap();
    for row in crate::hardware::bought(b) {
        hw.lots.push(Lot { name: row.short.clone(), qty: row.qty, parts: vec![], material: row.spec.clone(), thick: None, color: None, size: Vec3::ZERO, row: Some(row) });
    }
    groups.retain(|g| !g.lots.is_empty());
    let names = model.parts.iter().map(|p| intern(&p.name)).collect();
    Some(Plan { groups, guide: guide::guide(model, GUIDE_MS), names })
}

/// Two decimals at most.
pub fn num(x: f64) -> String {
    let s = format!("{x:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

// ---------------------------------------------------------------- colours

/// What a whole print can be made in: filament colours, and what they are called.
pub const SPOOLS: [(&str, u32); 6] = [("Pearl white", 0xeceaf2), ("Rose pink", 0xe05a98), ("Violet", 0x9a6bd8), ("Sky blue", 0x45a9d8), ("Marigold", 0xf0b429), ("Charcoal", 0x33353b)];

/// More colours, to name those of a design.
const NAMED: [(&str, u32); 18] = [
    ("White", 0xffffff),
    ("Light gray", 0xc4c8ce),
    ("Gray", 0x8a8f98),
    ("Dark gray", 0x55585f),
    ("Black", 0x101114),
    ("Red", 0xd63a32),
    ("Orange", 0xee7a2c),
    ("Yellow", 0xf4d53c),
    ("Lime", 0x9ccf3a),
    ("Green", 0x3f9d4e),
    ("Dark green", 0x23573a),
    ("Teal", 0x2a9d97),
    ("Blue", 0x3b6fd4),
    ("Steel blue", 0x4a6fa1),
    ("Navy", 0x22315e),
    ("Purple", 0x6b3fa0),
    ("Brown", 0x7a5236),
    ("Beige", 0xdcc7a1),
];

pub fn color_name(c: Color32) -> &'static str {
    let d = |h: u32| {
        let k = crate::theme::hex(h);
        let s = |a: u8, b: u8, w: i32| (a as i32 - b as i32).pow(2) * w;
        s(k.r(), c.r(), 3) + s(k.g(), c.g(), 4) + s(k.b(), c.b(), 2)
    };
    SPOOLS.iter().chain(&NAMED).min_by_key(|n| d(n.1)).unwrap().0
}

// ---------------------------------------------------------------- beds

/// The beds one can choose of, mm.
pub const BEDS: [[f64; 2]; 3] = [[180.0, 180.0], [220.0, 220.0], [256.0, 256.0]];

/// A part lying on a bed: turned, then moved, from where it is in the design. The bed's middle is
/// the origin.
#[derive(Clone)]
pub struct Lying {
    pub part: &'static str,
    pub rot: Rot,
    pub to: Vec3,
}

#[derive(Clone)]
pub struct Bed {
    pub material: String,
    /// None: the app's colour, or the one colour all is printed in.
    pub color: Option<Color32>,
    pub parts: Vec<Lying>,
    /// It holds a part larger than it is.
    pub over: bool,
}

pub fn turn(r: &Rot) -> Mat3 {
    let m = r.0.map(|r| r.map(|x| x as f32));
    Mat3::from_cols(vec3(m[0][0], m[1][0], m[2][0]), vec3(m[0][1], m[1][1], m[2][1]), vec3(m[0][2], m[1][2], m[2][2]))
}

/// The printed parts laid out on beds of `size`, those of one material together, and unless they
/// are all in one colour those of one colour.
pub fn beds(b: &Build, plan: &Plan, size: [f64; 2], one_color: bool) -> Vec<Bed> {
    let Some(g) = plan.group(Way::Printed) else { return vec![] };
    let mut runs: Vec<(&str, Option<Color32>, Vec<&Part>)> = vec![];
    for l in &g.lots {
        let color = if one_color { None } else { l.color };
        let parts = l.parts.iter().filter_map(|n| b.part(n));
        match runs.iter_mut().find(|r| r.0 == l.material && r.1 == color) {
            Some(r) => r.2.extend(parts),
            None => runs.push((&l.material, color, parts.collect())),
        }
    }
    // (What prints together, already assembled, lies where it stands to each other, whatever each is
    // made of.)
    let print = |p: &Part| b.prints.iter().find(|x| x.part == p.name);
    let lead = |p: &Part| print(p).and_then(|x| x.together.clone());
    for k in 0..runs.len() {
        let moves: Vec<&Part> = runs[k].2.iter().copied().filter(|p| lead(p).is_some_and(|l| l != p.name)).collect();
        for p in moves {
            let l = lead(p).unwrap_or_default();
            if let Some(to) = runs.iter().position(|r| r.2.iter().any(|q| q.name == l)).filter(|to| *to != k) {
                runs[k].2.retain(|q| q.name != p.name);
                runs[to].2.push(p);
            }
        }
    }
    let mut out = vec![];
    for (material, color, parts) in runs {
        let sets = ploceus_eval::printing::sets(&parts.iter().map(|p| print(p)).collect::<Vec<_>>());
        let rots: Vec<Rot> = parts.iter().map(|p| print(p).map_or(Rot::IDENTITY, |x| x.rot())).collect();
        let outlines: Vec<_> = sets
            .iter()
            .map(|set| {
                layout::outline(set.iter().flat_map(|&k| {
                    let m = turn(&rots[k]);
                    parts[k].tris.iter().flatten().map(move |v| m * *v).map(|v| [v.x as f64, v.y as f64])
                }))
            })
            .collect();
        let first = out.len();
        for s in layout::pack(&outlines, size) {
            while out.len() <= first + s.plate {
                out.push(Bed { material: material.to_string(), color, parts: vec![], over: false });
            }
            let set = &sets[s.item];
            let rot = rots[set[0]].spun(s.turn);
            let m = turn(&rot);
            let lo = set.iter().flat_map(|&k| parts[k].tris.iter().flatten()).fold(Vec3::MAX, |lo, v| lo.min(m * *v));
            let bed: &mut Bed = &mut out[first + s.plate];
            bed.over |= !s.fits;
            let to = vec3((s.x - size[0] / 2.0) as f32, (s.y - size[1] / 2.0) as f32, 0.0) - lo;
            bed.parts.extend(set.iter().map(|&k| Lying { part: parts[k].name, rot, to }));
        }
    }
    out
}

/// A bed's parts as a design of their own, for the 3D view.
pub fn on_bed(b: &Build, bed: &Bed) -> Build {
    let parts = bed.parts.iter().filter_map(|l| Some(moved(b.part(l.part)?, turn(&l.rot), l.to))).collect();
    Build { parts, ..Build::empty() }
}

fn moved(p: &Part, m: Mat3, to: Vec3) -> Part {
    let mut q = p.clone();
    for v in q.tris.iter_mut().flatten().chain(q.edges.iter_mut().flatten()) {
        *v = m * *v + to;
    }
    for n in q.normals.iter_mut().flatten() {
        *n = m * *n;
    }
    (q.lo, q.hi) = q.tris.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
    q
}

// ---------------------------------------------------------------- the kit

/// Every single thing that goes together as a part of its own, so that each can move by itself.
pub struct Kit {
    pub build: Arc<Build>,
    pub kind: crate::data::ModelKind,
    /// The made parts, which print in one colour if asked to.
    pub made: Vec<&'static str>,
    /// Things bought that are still being built, and so are not there yet.
    pub waiting: bool,
}

/// What a thing of the guide is called in the kit.
pub fn kit_name(plan: &Plan, it: Item) -> &'static str {
    match it {
        Item::Part(i) => plan.names[i],
        Item::Bought(l, k) => intern(&format!("bought:{l}:{k}")),
        Item::Nut(l, k) => intern(&format!("nut:{l}:{k}")),
    }
}

pub fn kit(ctx: &egui::Context, b: &Build) -> Kit {
    let mut parts: Vec<Part> = vec![];
    let mut made = vec![];
    for p in &b.parts {
        let mut q = p.clone();
        if p.ours {
            made.push(p.name);
        } else if let Some(h) = b.hardware.iter().find(|h| h.line.part.as_deref() == Some(p.name)) {
            // A bought part is solid here, in its own colours.
            q.reference = false;
            q.look = q.faces.iter().map(|f| shelf::color_of(&f.feature, &h.line.look)).collect();
        } else if b.hardware.iter().any(|h| h.line.drawn.iter().any(|d| d == p.name)) {
            q = p.solid();
        }
        parts.push(q);
    }
    let mut waiting = false;
    let v = |p: ploceus_geom::Vec3| vec3(p.x as f32, p.y as f32, p.z as f32);
    for (l, h) in b.hardware.iter().enumerate() {
        let nuts = h.line.nuts.as_ref();
        let sets = [("bought", h.line.design.as_deref(), &h.line.look[..], &h.line.placed[..]), ("nut", nuts.map(|n| n.0.as_str()), &[][..], nuts.map_or(&[][..], |n| &n.1[..]))];
        for (word, design, look, placed) in sets {
            let Some(design) = design.filter(|_| !placed.is_empty()) else { continue };
            match shelf::model(ctx, design, look) {
                Load::Building => waiting = true,
                Load::Nothing => {}
                Load::Ready(m) => {
                    let one = loose(&m);
                    for (k, (_, f)) in placed.iter().enumerate() {
                        let mut q = moved(&one, Mat3::from_cols(v(f.x), v(f.y), v(f.z)), v(f.origin));
                        q.name = intern(&format!("{word}:{l}:{k}"));
                        parts.push(q);
                    }
                }
            }
        }
    }
    let kind = crate::real::register(Build { parts, ..Build::empty() });
    Kit { build: crate::real::get(kind).expect("just registered"), kind, made, waiting }
}

/// A bought thing's model as a part: a face for each thing it is made of.
fn loose(m: &shelf::Model) -> Part {
    let (mut tris, mut normals, mut tri_face, mut face_ranges, mut faces, mut look) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    for (k, mat) in m.mats.iter().enumerate() {
        let from = tris.len();
        for t in m.tris.iter().filter(|t| t.m == k) {
            tris.push(t.p);
            normals.push(t.n);
            tri_face.push(k as u32);
        }
        face_ranges.push((k as u32, from as u32, (tris.len() - from) as u32));
        faces.push(Face { feature: String::new(), role: String::new(), instance: 0, merged: vec![], area: 0.0, plane: None, surface: "", radius: None });
        look.push(mat.srgb);
    }
    Part { name: "", reference: false, ours: false, of: None, material: None, made: None, color: None, look, tris, normals, tri_face, face_ranges, faces, edges: vec![], edge_faces: vec![], lo: m.lo, hi: m.hi, volume: 0.0, weighs: None, features: vec![] }
}

/// The points of a part furthest out in a view from `dir`, to frame it by.
pub fn extremes(p: &Part, dir: Vec3) -> Vec<Vec3> {
    furthest(&p.tris, dir)
}

/// The same for a picture of it, which goes by the largest of small bodies far apart.
pub fn pictured(p: &Part, dir: Vec3) -> Vec<Vec3> {
    furthest(crate::real::closeup(&p.tris).as_ref().unwrap_or(&p.tris), dir)
}

fn furthest(tris: &[[Vec3; 3]], dir: Vec3) -> Vec<Vec3> {
    let fwd = -dir.normalize_or(Vec3::Y);
    let right = fwd.cross(if fwd.z.abs() > 0.99 { Vec3::X } else { Vec3::Z }).normalize();
    let up = right.cross(fwd);
    let mut best = [(f32::MIN, Vec3::ZERO); 16];
    let ways: [Vec3; 16] = std::array::from_fn(|k| {
        let a = k as f32 / 16.0 * std::f32::consts::TAU;
        right * a.cos() + up * a.sin()
    });
    for v in tris.iter().flatten() {
        for (b, w) in best.iter_mut().zip(&ways) {
            let d = v.dot(*w);
            if d > b.0 {
                *b = (d, *v);
            }
        }
    }
    best.iter().filter(|b| b.0 > f32::MIN).map(|b| b.1).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unicorn() -> Build {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/ploceus-eval/tests/fixtures/assembly_unicorn.weave");
        crate::real::build(&std::fs::read_to_string(&path).unwrap(), &path)
    }

    #[test]
    fn the_sample_has_every_group_and_packs_on_beds() {
        let b = unicorn();
        assert_eq!(b.errors, 0);
        let plan = make(&b).unwrap();
        let counts: Vec<(Way, u32)> = plan.groups.iter().map(|g| (g.way, g.count())).collect();
        assert_eq!(counts, [(Way::Printed, 5), (Way::Cut, 6), (Way::Bent, 2), (Way::Machined, 8), (Way::Moulded, 12), (Way::Cast, 1), (Way::Hardware, 7)]);
        assert_eq!(plan.groups.iter().map(|g| g.count()).sum::<u32>(), 41);
        let hw: Vec<(String, String, u32)> = plan.group(Way::Hardware).unwrap().lots.iter().map(|l| (l.name.clone(), l.material.clone(), l.qty)).collect();
        assert!(hw.contains(&("Hex head bolt".into(), "M4 × 70 mm, part threaded".into(), 2)), "{hw:?}");
        assert!(hw.contains(&("Nylon insert lock nut".into(), "M4".into(), 2)), "{hw:?}");
        assert!(hw.contains(&("Micro metal gear motor".into(), "N20-HPCB".into(), 1)), "{hw:?}");
        assert!(hw.contains(&("Safety eye".into(), "6 mm".into(), 2)), "{hw:?}");
        // By colour: white, pink and the resin horn. In one colour the two materials are left.
        for (one, n) in [(false, 3), (true, 2)] {
            let beds = beds(&b, &plan, [180.0, 180.0], one);
            assert_eq!(beds.len(), n);
            assert_eq!(beds.iter().map(|x| x.parts.len()).sum::<usize>(), 5);
            for bed in &beds {
                assert!(!bed.over);
                for p in &on_bed(&b, bed).parts {
                    assert!(p.lo.z.abs() < 1e-3 && p.lo.x >= -90.0 && p.lo.y >= -90.0 && p.hi.x <= 90.0 && p.hi.y <= 90.0, "{} {:?} {:?}", p.name, p.lo, p.hi);
                }
            }
        }
        // Everything goes in once, and has a lot.
        let all: Vec<Item> = plan.guide.stages.iter().flat_map(|s| s.pieces.iter().map(|p| p.item)).collect();
        assert_eq!(all.len(), 41);
        assert!(all.iter().all(|i| plan.lot(*i).is_some()));
        assert!(plan.guide.stages.iter().all(|s| s.stuck.is_none()));
    }

    #[test]
    fn colours_have_names() {
        assert_eq!(color_name(crate::theme::hex(0xe05a98)), "Rose pink");
        assert_eq!(color_name(crate::theme::hex(0x000000)), "Black");
        assert_eq!(color_name(crate::theme::hex(0xff0000)), "Red");
    }
}
