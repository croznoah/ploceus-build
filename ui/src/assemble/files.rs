//! The files a design is made from, as whoever makes each part wants them: beds of printed parts
//! ready to slice, flat patterns and solids of what is cut or bent, solids of what is machined,
//! moulded or cast (with drawings of what is machined), and lists of what to buy and make;
//! with everything, the whole design as one solid model and the drawings of all of it too.
//! They go in `exports` beside the design: one file, or a ZIP with a folder for each way of making.

use std::path::Path;
use std::sync::Arc;

use egui::Color32;
use ploceus_drawing::{Copies, Doc};
use ploceus_eval::PartModel;
use ploceus_eval::printing::pose::{Rot, SIDES};
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::step::{StepPart, write_step};
use ploceus_kernel::threemf::{ThreeMfPart, write_3mf_with, zip};
use ploceus_kernel::{Mesh, MeshParams, tessellate_clean};

use super::Shown;
use super::kept::Kept;
use super::plan::{self, Bed, Way, color_name, num};
use crate::icons;
use crate::model_view::menu::pretty;
use crate::real::Build;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Want {
    All,
    Group(Way),
    Bed(usize),
    /// A lot, by its id.
    Part(&'static str, Format),
}

/// What a part by itself comes as.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Format {
    Drawing,
    Step,
    Dxf,
    ThreeMf,
    Stl,
}

impl Format {
    /// Its name, its icon and what it is for.
    pub fn about(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Format::Drawing => ("Drawing", icons::RULER, "Dimensioned PDF"),
            Format::Step => ("STEP", icons::FILE_BOX, "Exact solid for any CAD tool"),
            Format::Dxf => ("DXF", icons::SCISSORS, "Flat pattern, to cut"),
            Format::ThreeMf => ("3MF", icons::LAYERS, "To print, with its colour and material"),
            Format::Stl => ("STL", icons::BOX, "To print, the shape alone"),
        }
    }
}

/// What whoever makes these parts can use, the likeliest first.
pub fn formats(b: &Build, w: Way, parts: &[&'static str]) -> Vec<Format> {
    let flat = || b.makings.iter().any(|m| parts.contains(&m.part.as_str()) && matches!(m.flat, Some(Ok(_))));
    match w {
        Way::Printed => vec![Format::ThreeMf, Format::Stl, Format::Step, Format::Drawing],
        Way::Cut | Way::Bent if flat() => vec![Format::Dxf, Format::Step, Format::Drawing],
        Way::Hardware => vec![],
        _ => vec![Format::Step, Format::Drawing],
    }
}

/// The parts of a lot that are not the same as another of it: each with what to call it, and how many.
fn kinds<'a>(b: &'a Build, name: &str, parts: &[&'static str]) -> Vec<(&'a PartModel, Copies)> {
    let Some(model) = &b.model else { return vec![] };
    let all: Vec<&PartModel> = parts.iter().filter_map(|n| model.parts.iter().find(|p| p.name == *n)).collect();
    let each = distinct(&all);
    let one = each.len() == 1;
    each.into_iter().map(|(pm, count)| (pm, Copies { name: if one { name.to_string() } else { pretty(&pm.name) }, count })).collect()
}

/// The drawing of a lot, sheet by sheet.
pub fn drawing(b: &Build, name: &str, parts: &[&'static str]) -> Vec<Doc> {
    let Some(model) = &b.model else { return vec![] };
    let each: Vec<_> = kinds(b, name, parts).into_iter().map(|(p, c)| (p, Some(c))).collect();
    sheets(model, &each)
}

fn sheets(model: &ploceus_eval::Model, parts: &[(&PartModel, Option<Copies>)]) -> Vec<Doc> {
    let day = crate::agent::Local::at(crate::agent::unix_now());
    let date = format!("{:04}-{:02}-{:02}", day.year, day.month, day.day);
    ploceus_drawing::sheets_of(model, parts, ploceus_drawing::Sheet::A4, &date).into_iter().map(|s| s.doc).collect()
}

/// A line of the parts list.
struct Listed {
    way: Way,
    name: String,
    qty: u32,
    parts: Vec<&'static str>,
    stock: String,
    size: glam::Vec3,
}

/// What to write, with all it takes: the tab may move on while it is written.
pub struct Order {
    want: Want,
    build: Arc<Build>,
    lots: Vec<Listed>,
    beds: Vec<Bed>,
    bed: [f64; 2],
    /// Printed all in this.
    one: Option<Color32>,
    /// The colour of parts without one.
    theme: Color32,
    stl: bool,
}

/// Finer than what is on the screen: what a printer gets.
const PRINT_MESH: MeshParams = MeshParams { chord_tol: 0.005, max_angle: 0.1 };

type Files = Vec<(String, Vec<u8>)>;

impl Order {
    pub fn new(want: Want, s: &Shown, kept: &Kept) -> Order {
        let bed = super::beds::size_of(s, kept);
        Order {
            want,
            build: s.build.clone(),
            lots: s.plan.groups.iter().flat_map(|g| g.lots.iter().map(|l| Listed { way: g.way, name: l.name.clone(), qty: l.qty, parts: l.parts.clone(), stock: l.stock(), size: l.size })).collect(),
            beds: plan::beds(&s.build, &s.plan, bed, kept.color.is_some()),
            bed,
            one: kept.color.and_then(|k| plan::SPOOLS.get(k)).map(|c| crate::theme::hex(c.1)),
            theme: s.theme,
            stl: kept.stl,
        }
    }

    /// "the sheet cut parts".
    pub fn says(&self) -> String {
        match self.want {
            Want::All => "everything".into(),
            Want::Group(Way::Hardware) => "the hardware list".into(),
            Want::Group(w) => format!("the {} parts", if w == Way::Printed { "3D printed".into() } else { w.title().to_lowercase() }),
            Want::Bed(k) => format!("bed {}", k + 1),
            Want::Part(id, f) => {
                let name = self.lots.iter().find(|l| l.parts.first() == Some(&id)).map_or("the part".into(), |l| l.name.clone());
                if f == Format::Drawing { format!("the drawing of {name}") } else { format!("{name} as {}", f.about().0) }
            }
        }
    }

    /// Write it beside the design at `path`; what to tell of it.
    pub fn write(&self, path: &Path) -> Result<String, String> {
        let title = crate::export::name(self.build.design.as_ref(), path);
        let dir = path.parent().unwrap_or(Path::new(".")).join("exports");
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
        let put = |name: String, data: &[u8]| -> Result<String, String> {
            let f = dir.join(name);
            std::fs::write(&f, data).map_err(|e| format!("Cannot write {}: {e}", f.display()))?;
            Ok(f.display().to_string())
        };
        match self.want {
            Want::Bed(k) => {
                let (name, data) = self.bed_file(k).ok_or("That bed is not there any more")?;
                Ok(format!("Exported bed {} to {}", k + 1, put(format!("{title} {name}"), &data)?))
            }
            Want::Part(id, f) => {
                let (name, mut files) = self.lot_files(id, f)?;
                let list: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
                let at = if list.len() > 1 { put(format!("{title} {name} {}.zip", f.about().0), &zip(&list))? } else { let (n, d) = files.remove(0); put(format!("{title} {n}"), &d)? };
                Ok(format!("Exported {} to {at}", self.says()))
            }
            Want::Group(Way::Hardware) => Ok(format!("Exported the hardware list to {}", put(format!("{title} hardware.csv"), self.hardware().as_bytes())?)),
            _ => {
                let files = self.files()?;
                let n = files.len();
                let what = match self.want {
                    Want::Group(w) => format!("{title} {}", w.title().to_lowercase()),
                    _ => format!("{title} assembly"),
                };
                let list: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
                Ok(format!("Exported {n} file{} to {}", if n == 1 { "" } else { "s" }, put(format!("{what}.zip"), &zip(&list))?))
            }
        }
    }

    fn files(&self) -> Result<Files, String> {
        let one = |w: Way| self.want == Want::All || self.want == Want::Group(w);
        let mut out: Files = vec![];
        for w in Way::ALL.into_iter().filter(|w| one(*w) && self.lots.iter().any(|l| l.way == *w)) {
            // (A folder for each when there is more than one group.)
            let folder = if self.want == Want::All { format!("{}/", w.title()) } else { String::new() };
            match w {
                Way::Printed => out.extend((0..self.beds.len()).filter_map(|k| self.bed_file(k)).map(|(n, d)| (format!("{folder}{n}"), d))),
                Way::Hardware => out.push(("Hardware.csv".into(), self.hardware().into_bytes())),
                _ => self.solids(w, &folder, &mut out)?,
            }
        }
        if self.want == Want::All {
            self.whole(&mut out)?;
        }
        out.push(("Parts and hardware.csv".into(), self.list().into_bytes()));
        Ok(out)
    }

    /// The design as one solid model, every part where it goes, and the drawings of all that is made.
    fn whole(&self, out: &mut Files) -> Result<(), String> {
        let model = self.build.model.as_ref().ok_or("The design has not built yet")?;
        // (Those there for reference stand for things that exist already.)
        let parts: Vec<StepPart> =
            model.parts.iter().filter(|p| !p.reference).filter_map(|p| Some(StepPart { name: &p.name, body: p.body.as_ref()?, colour: Some(self.color(&p.name)) })).collect();
        if parts.is_empty() {
            return Ok(());
        }
        let mut data = vec![];
        write_step(self.build.design.as_ref().map_or("assembly", |d| d.0.as_str()), &parts, &mut data).map_err(|e| format!("Cannot write the assembly: {e}"))?;
        out.push(("Assembly.step".into(), data));
        let made: Vec<_> = self.lots.iter().filter(|l| l.way != Way::Hardware).flat_map(|l| kinds(&self.build, &l.name, &l.parts)).filter(|(p, _)| p.body.is_some()).map(|(p, c)| (p, Some(c))).collect();
        if !made.is_empty() {
            out.push(("Drawings.pdf".into(), ploceus_drawing::to_pdf(&sheets(model, &made), "Drawings")));
        }
        Ok(())
    }

    fn part(&self, name: &str) -> Option<&PartModel> {
        self.build.model.as_ref()?.parts.iter().find(|p| p.name == name)
    }

    fn color(&self, name: &str) -> [f64; 3] {
        let c = self.one.or_else(|| self.build.part(name)?.color).unwrap_or(self.theme);
        [c.r(), c.g(), c.b()].map(|v| v as f64 / 255.0)
    }

    /// A bed's parts as they lie on it, its near left corner at the origin.
    fn bed_file(&self, k: usize) -> Option<(String, Vec<u8>)> {
        let bed = self.beds.get(k)?;
        let meshes: Vec<(&'static str, Mesh)> = bed
            .parts
            .iter()
            .filter_map(|l| {
                let mut m = self.mesh(self.part(l.part)?, &l.rot)?;
                let to = v3(l.to.x as f64 + self.bed[0] / 2.0, l.to.y as f64 + self.bed[1] / 2.0, 0.0);
                // (On the bed exactly.)
                let low = m.positions.iter().fold(f64::MAX, |a, p| a.min(p.z));
                for p in &mut m.positions {
                    *p = *p + to - v3(0.0, 0.0, low);
                }
                Some((l.part, m))
            })
            .collect();
        let mut out = vec![];
        let given = bed.material != plan::NO_MATERIAL;
        let name = format!("Bed {}{}{}", k + 1, if given { format!(" {}", bed.material) } else { String::new() }, self.bed_color(bed).map(|c| format!(" {c}")).unwrap_or_default());
        if self.stl {
            let mut all = Mesh::default();
            for (_, m) in meshes {
                let from = all.positions.len() as u32;
                all.positions.extend(m.positions);
                all.triangles.extend(m.triangles.iter().map(|t| t.map(|i| i + from)));
                all.tri_face.extend(m.tri_face);
            }
            ploceus_kernel::stl::write_stl(&all, &name, &mut out).ok()?;
            return Some((format!("{name}.stl"), out));
        }
        let parts: Vec<ThreeMfPart> = meshes.iter().map(|(name, mesh)| ThreeMfPart { name, mesh, colour: self.color(name) }).collect();
        write_3mf_with(&parts, &if given { vec![bed.material.as_str(); parts.len()] } else { vec![] }, &mut out).ok()?;
        Some((format!("{name}.3mf"), out))
    }

    fn bed_color(&self, b: &Bed) -> Option<&'static str> {
        self.one.or(b.color).map(color_name)
    }

    /// A lot's own files, one for each part of it that is not the same as another, and its name.
    fn lot_files(&self, id: &str, f: Format) -> Result<(String, Files), String> {
        let model = self.build.model.as_ref().ok_or("The design has not built yet")?;
        let l = self.lots.iter().find(|l| l.parts.first() == Some(&id)).ok_or("That part is not there any more")?;
        let each = kinds(&self.build, &l.name, &l.parts);
        let mut out: Files = vec![];
        if f == Format::Drawing {
            let all: Vec<_> = each.into_iter().map(|(p, c)| (p, Some(c))).collect();
            out.push((format!("{} drawing.pdf", l.name), ploceus_drawing::to_pdf(&sheets(model, &all), &l.name)));
            return Ok((l.name.clone(), out));
        }
        for (pm, c) in each {
            let body = pm.body.as_ref().ok_or_else(|| format!("{} did not build", c.name))?;
            let name = if c.count > 1 { format!("{} x{}", c.name, c.count) } else { c.name.clone() };
            let bad = |e: std::io::Error| format!("Cannot write {name}: {e}");
            let mut data = vec![];
            let ext = match f {
                Format::Step => {
                    write_step(&pm.name, &[StepPart { name: &pm.name, body, colour: Some(self.color(&pm.name)) }], &mut data).map_err(bad)?;
                    "step"
                }
                Format::Dxf => {
                    let flat = self.build.makings.iter().find(|m| m.part == pm.name).and_then(|m| m.flat.as_ref()).ok_or_else(|| format!("{} is not cut from sheet", c.name))?;
                    data = ploceus_drawing::to_dxf(flat.as_ref().map_err(|e| format!("No flat pattern of {}: {}", c.name, e.replace('`', "")))?, model.inches).into();
                    "dxf"
                }
                Format::ThreeMf | Format::Stl => {
                    // On the side it prints on, its near left corner at the origin.
                    let rot = self.build.prints.iter().find(|x| x.part == pm.name).map_or(Rot::IDENTITY, |x| x.rot());
                    let mut m = self.mesh(pm, &rot).ok_or_else(|| format!("{} did not build", c.name))?;
                    let low = m.positions.iter().fold(v3(f64::MAX, f64::MAX, f64::MAX), |a, p| v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)));
                    m.positions.iter_mut().for_each(|p| *p = *p - low);
                    if f == Format::Stl {
                        ploceus_kernel::stl::write_stl(&m, &c.name, &mut data).map_err(bad)?;
                        "stl"
                    } else {
                        write_3mf_with(&[ThreeMfPart { name: &pm.name, mesh: &m, colour: self.color(&pm.name) }], &[l.stock.as_str()], &mut data).map_err(bad)?;
                        "3mf"
                    }
                }
                Format::Drawing => unreachable!("written above"),
            };
            out.push((format!("{name}.{ext}"), data));
        }
        if out.is_empty() { Err(format!("{} did not build", l.name)) } else { Ok((l.name.clone(), out)) }
    }

    /// A part as it is printed, turned.
    fn mesh(&self, pm: &PartModel, rot: &Rot) -> Option<Mesh> {
        // (A part with a lattice core carries it in its mesh.)
        let mut m = ploceus_eval::infill::with_core(pm, tessellate_clean(pm.body.as_ref()?, &PRINT_MESH), 4_000_000);
        m.positions.iter_mut().for_each(|p| *p = rot.apply(*p));
        Some(m)
    }

    /// A solid for each part out of a group that is not the same as another, with how many, and
    /// what else whoever makes it wants.
    fn solids(&self, w: Way, folder: &str, out: &mut Files) -> Result<(), String> {
        let model = self.build.model.as_ref().ok_or("The design has not built yet")?;
        let mut drawn = vec![];
        for l in self.lots.iter().filter(|l| l.way == w) {
            for (pm, copies) in kinds(&self.build, &l.name, &l.parts) {
                let n = copies.count;
                let name = format!("{}{}", pm.name, if n > 1 { format!(" x{n}") } else { String::new() });
                let Some(body) = &pm.body else { continue };
                let mut data = vec![];
                write_step(&pm.name, &[StepPart { name: &pm.name, body, colour: Some(self.color(&pm.name)) }], &mut data).map_err(|e| format!("Cannot write {name}: {e}"))?;
                out.push((format!("{folder}{name}.step"), data));
                if matches!(w, Way::Cut | Way::Bent)
                    && let Some(Ok(flat)) = model.makings.iter().find(|m| m.part == pm.name).and_then(|m| m.flat.as_ref())
                {
                    out.push((format!("{folder}{name}.dxf"), ploceus_drawing::to_dxf(flat, model.inches).into()));
                }
                drawn.push((pm, Some(copies)));
            }
        }
        if w == Way::Machined {
            out.push((format!("{folder}Drawings.pdf"), ploceus_drawing::to_pdf(&sheets(model, &drawn), "Machined parts")));
        }
        Ok(())
    }

    fn list(&self) -> String {
        let mut out = "Group,Quantity,Item,Material or size,Size (mm)\n".to_string();
        for l in &self.lots {
            let size = if l.size == glam::Vec3::ZERO { String::new() } else { size_text(l.size) };
            out += &format!("{},{},{},{},{}\n", l.way.title(), l.qty, cell(&l.name), cell(&l.stock), cell(&size));
        }
        out
    }

    fn hardware(&self) -> String {
        let mut out = "Quantity,Item,Size\n".to_string();
        for l in self.lots.iter().filter(|l| l.way == Way::Hardware) {
            out += &format!("{},{},{}\n", l.qty, cell(&l.name), cell(&l.stock));
        }
        out
    }
}

fn cell(s: &str) -> String {
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// "42.47 × 42.47 × 6".
pub fn size_text(d: glam::Vec3) -> String {
    d.to_array().map(|v| num(v as f64)).join(" × ")
}

/// Those of `parts` that are not another of them turned, each with how many it stands for. (Parts
/// that mirror each other are alike to look at, and not the same to make.)
fn distinct<'a>(parts: &[&'a PartModel]) -> Vec<(&'a PartModel, usize)> {
    let mut out: Vec<(&PartModel, usize)> = vec![];
    for p in parts {
        match out.iter_mut().find(|o| turned_copy(o.0, p)) {
            Some(o) => o.1 += 1,
            None => out.push((p, 1)),
        }
    }
    out
}

/// Whether one is the other moved, and turned by quarters.
fn turned_copy(a: &PartModel, b: &PartModel) -> bool {
    let corners = |p: &PartModel| -> Vec<Vec3> {
        let Some(b) = &p.body else { return vec![] };
        let v: Vec<Vec3> = b.vertices.iter().map(|v| v.point).collect();
        let c = v.iter().fold(Vec3::ZERO, |a, p| a + *p) * (1.0 / v.len().max(1) as f64);
        v.into_iter().map(|p| p - c).collect()
    };
    let (va, vb) = (corners(a), corners(b));
    if va.is_empty() || va.len() != vb.len() || va.len() > 4000 {
        return false;
    }
    // (Where the round faces are, and how big, by their centres.)
    let mut turns: Vec<Rot> = vec![];
    for s in SIDES {
        let mut r = Rot::for_side(s);
        for _ in 0..4 {
            turns.push(r);
            r = r.spun(90.0);
        }
    }
    let key = |p: Vec3| [p.x, p.y, p.z].map(|x| (x * 200.0).round() as i64);
    let near = |set: &std::collections::HashSet<[i64; 3]>, p: Vec3| {
        let k = key(p);
        (-1..=1).any(|x| (-1..=1).any(|y| (-1..=1).any(|z| set.contains(&[k[0] + x, k[1] + y, k[2] + z]))))
    };
    let set: std::collections::HashSet<[i64; 3]> = va.iter().map(|p| key(*p)).collect();
    turns.iter().any(|r| vb.iter().all(|p| near(&set, r.apply(*p))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(want: Want, stl: bool, one: bool) -> Order {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/ploceus-eval/tests/fixtures/assembly_unicorn.weave");
        let b = crate::real::build(&std::fs::read_to_string(&path).unwrap(), &path);
        let p = plan::make(&b).unwrap();
        Order {
            want,
            lots: p.groups.iter().flat_map(|g| g.lots.iter().map(|l| Listed { way: g.way, name: l.name.clone(), qty: l.qty, parts: l.parts.clone(), stock: l.stock(), size: l.size })).collect(),
            beds: plan::beds(&b, &p, [180.0, 180.0], one),
            bed: [180.0, 180.0],
            one: one.then_some(Color32::WHITE),
            theme: Color32::GRAY,
            stl,
            build: Arc::new(b),
        }
    }

    #[test]
    fn everything_has_its_files() {
        let o = order(Want::All, false, false);
        let files = o.files().unwrap();
        let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
        for want in [
            "3D printed/Bed 1 PLA Pearl white.3mf",
            "3D printed/Bed 2 PLA Rose pink.3mf",
            "3D printed/Bed 3 Photopolymer resin Marigold.3mf",
            "Sheet cut/leg_front_left x4.step",
            "Sheet cut/leg_front_left x4.dxf",
            "Sheet cut/wing_front x2.dxf",
            "Sheet bent/drive_plate.step",
            "Machined/side_gear_left x2.step",
            "Machined/Drawings.pdf",
            "Moulded/wheel_front_left x4.step",
            "Cast/drive_gear.step",
            "Hardware.csv",
            "Assembly.step",
            "Drawings.pdf",
            "Parts and hardware.csv",
        ] {
            assert!(names.contains(&want), "{want} in {names:#?}");
        }
        assert!(files.iter().all(|f| !f.1.is_empty()));
        // The whole model has every part that built, each once.
        let step = String::from_utf8_lossy(&files.iter().find(|f| f.0 == "Assembly.step").unwrap().1).into_owned();
        let made = o.build.model.as_ref().unwrap().parts.iter().filter(|p| !p.reference && p.body.is_some()).count();
        assert_eq!(step.matches("MANIFOLD_SOLID_BREP(").count().max(step.matches("BREP_WITH_VOIDS(").count()), made);
        let list = o.list();
        assert!(list.contains("Sheet cut,4,Leg,Birch plywood · 5 mm,"), "{list}");
        assert!(o.hardware().contains("2,Hex head bolt,\"M4 × 70 mm, part threaded\""), "{}", o.hardware());
        // Written, it is a ZIP beside the design.
        let dir = tempfile::tempdir().unwrap();
        let said = Order { want: Want::Group(Way::Cut), ..o }.write(&dir.path().join("unicorn.weave")).unwrap();
        assert!(said.starts_with("Exported 5 files to ") && said.ends_with(" sheet cut.zip"), "{said}");
    }

    #[test]
    fn a_part_is_written_by_itself_as_what_suits_it() {
        let o = order(Want::All, false, false);
        let lot = |n: &str| o.lots.iter().find(|l| l.name == n).unwrap();
        let give = |n: &str| formats(&o.build, lot(n).way, &lot(n).parts);
        assert_eq!(give("Body"), [Format::ThreeMf, Format::Stl, Format::Step, Format::Drawing]);
        assert_eq!(give("Leg"), [Format::Dxf, Format::Step, Format::Drawing]);
        assert_eq!(give("Side gear"), [Format::Step, Format::Drawing]);
        // Everything offered can be written.
        for l in o.lots.iter().filter(|l| l.way != Way::Hardware) {
            for f in formats(&o.build, l.way, &l.parts) {
                let (_, files) = o.lot_files(l.parts[0], f).unwrap();
                assert!(!files.is_empty() && files.iter().all(|f| f.1.len() > 200), "{} {f:?}", l.name);
            }
        }
        let gear = lot("Side gear").parts[0];
        assert_eq!(o.lot_files(gear, Format::Step).unwrap().1[0].0, "Side gear x2.step");
        let sheets = drawing(&o.build, "Side gear", &lot("Side gear").parts);
        let says = |w: &str| sheets[0].items.iter().any(|i| matches!(i, ploceus_drawing::Item::Text { s, .. } if s == w));
        assert!(sheets.len() == 1 && says("Side gear") && says("QUANTITY") && says("2"));
        let dir = tempfile::tempdir().unwrap();
        let said = Order { want: Want::Part(gear, Format::Drawing), ..o }.write(&dir.path().join("unicorn.weave")).unwrap();
        assert!(said.starts_with("Exported the drawing of Side gear to ") && said.ends_with("Walking unicorn Side gear drawing.pdf"), "{said}");
    }

    #[test]
    fn a_bed_is_written_where_its_parts_lie() {
        let o = order(Want::Bed(0), true, true);
        let (name, data) = o.bed_file(0).unwrap();
        assert_eq!(name, "Bed 1 PLA White.stl");
        // Every corner of every triangle is on the bed.
        let n = u32::from_le_bytes(data[80..84].try_into().unwrap()) as usize;
        let mut low = f32::MAX;
        for t in 0..n {
            for v in 1..4 {
                let c: [f32; 3] = std::array::from_fn(|k| f32::from_le_bytes(data[84 + t * 50 + v * 12 + k * 4..][..4].try_into().unwrap()));
                assert!((0.0..=180.0).contains(&c[0]) && (0.0..=180.0).contains(&c[1]), "{c:?}");
                low = low.min(c[2]);
            }
        }
        assert!(low.abs() < 1e-4 && n > 1000);
    }
}
