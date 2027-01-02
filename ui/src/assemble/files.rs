//! The files a design is made from, as whoever makes each part wants them: beds of printed parts
//! ready to slice, flat patterns and solids of what is cut or bent, solids of what is machined,
//! moulded or cast (with drawings of what is machined), and lists of what to buy and make;
//! with everything, the whole design as one solid model and the drawings of all of it too.
//! They go in `exports` beside the design, in a folder for each thing they are for (`exports::record`),
//! and each says in it what it is: so the Files tab shows it, and can make it again.

use std::path::Path;
use std::sync::Arc;

use egui::Color32;
use ploceus_drawing::{Copies, Doc};
use ploceus_eval::PartModel;
use ploceus_eval::printing::pose::{Rot, SIDES};
use ploceus_geom::{Vec3, v3};
use ploceus_kernel::step::{StepPart, write_step};
use ploceus_kernel::threemf::{ThreeMfPart, write_3mf_with};
use ploceus_kernel::{Mesh, MeshParams, tessellate_clean};

use super::Shown;
use super::kept::Kept;
use super::plan::{self, Bed, Way, color_name, num};
use crate::exports::record::{self, Kind, Record, Shape, Stamp};
use crate::icons;
use crate::model_view::menu::pretty;
use crate::real::Build;

#[derive(Clone, PartialEq, Debug)]
pub enum Want {
    All,
    Group(Way),
    Bed(usize),
    /// A lot, by its id.
    Part(&'static str, Format),
    /// All there is of one format (the Export menu): the beds, the whole design, each flat pattern.
    Every(Format),
    /// Files that were made before, by their keys.
    Again(Vec<String>),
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
    pub const ALL: [Format; 5] = [Format::Stl, Format::ThreeMf, Format::Step, Format::Dxf, Format::Drawing];

    fn ext(self) -> &'static str {
        match self {
            Format::Drawing => "pdf",
            Format::Step => "step",
            Format::Dxf => "dxf",
            Format::ThreeMf => "3mf",
            Format::Stl => "stl",
        }
    }

    /// Its name, its icon and what it is for.
    pub fn about(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Format::Drawing => ("Drawing", icons::RULER, "Dimensioned PDF"),
            Format::Step => ("STEP", icons::FILE_BOX, "Exact solid for any CAD tool"),
            Format::Dxf => ("DXF", icons::SCISSORS, "Flat pattern, to cut"),
            Format::ThreeMf => ("3MF", icons::LAYERS, "To print, with its color and material"),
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
    /// What it is of, and how thick that is.
    material: String,
    thick: Option<String>,
    size: glam::Vec3,
    /// A bought thing: what it is for, and its page.
    used: String,
    page: String,
}

/// One file: what is in it. By its key it is made again later, of the design as it is then.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Piece {
    /// A bed (from 0), as STL or 3MF.
    Bed(usize, bool),
    /// A part, by the name it has in the design.
    Part(&'static str, Format),
    /// The drawing of a lot, by its id.
    Drawing(&'static str),
    /// The drawings of all that is made one way, or of everything.
    Drawings(Option<Way>),
    /// The design as one solid model.
    Whole,
    /// The parts and what is bought.
    List,
    Hardware,
}

impl Piece {
    pub fn key(self) -> String {
        match self {
            Piece::Bed(k, stl) => format!("bed/{k}/{}", if stl { "stl" } else { "3mf" }),
            Piece::Part(p, f) => format!("part/{p}/{}", f.ext()),
            Piece::Drawing(id) => format!("drawing/{id}"),
            Piece::Drawings(None) => "drawings".into(),
            Piece::Drawings(Some(w)) => format!("drawings/{}", w.title()),
            Piece::Whole => "whole".into(),
            Piece::List => "list".into(),
            Piece::Hardware => "hardware".into(),
        }
    }

    pub fn of_key(key: &str) -> Option<Piece> {
        let mut at = key.split('/');
        Some(match (at.next()?, at.next(), at.next()) {
            ("bed", Some(k), Some(f)) => Piece::Bed(k.parse().ok()?, f == "stl"),
            ("part", Some(p), Some(f)) => Piece::Part(crate::real::intern(p), Format::ALL.into_iter().find(|x| x.ext() == f && *x != Format::Drawing)?),
            ("drawing", Some(id), None) => Piece::Drawing(crate::real::intern(id)),
            ("drawings", None, None) => Piece::Drawings(None),
            ("drawings", Some(w), None) => Piece::Drawings(Some(Way::ALL.into_iter().find(|x| x.title() == w)?)),
            ("whole", None, None) => Piece::Whole,
            ("list", None, None) => Piece::List,
            ("hardware", None, None) => Piece::Hardware,
            _ => return None,
        })
    }
}

/// What to write, with all it takes: the tab may move on while it is written.
pub struct Order {
    want: Want,
    build: Arc<Build>,
    lots: Vec<Listed>,
    /// What it takes to put it together, and the sizes.
    tools: Vec<(String, String)>,
    beds: Vec<Bed>,
    bed: [f64; 2],
    /// Printed all in this.
    one: Option<Color32>,
    /// The colour of parts without one.
    theme: Color32,
    stl: bool,
    /// The parts to make, each once: which lot it is of, and how many there are.
    made: std::cell::OnceCell<Vec<(usize, &'static str, Copies)>>,
}

/// Finer than what is on the screen: what a printer gets.
const PRINT_MESH: MeshParams = MeshParams { chord_tol: 0.005, max_angle: 0.1 };

/// What came of an export.
#[derive(Debug)]
pub struct Done {
    /// "Bed 1 is exported".
    pub said: String,
    /// The files, as they say what they are.
    pub files: Vec<Record>,
}

impl Order {
    pub fn new(want: Want, s: &Shown, kept: &Kept) -> Order {
        Order::of(want, s.build.clone(), &s.plan, kept, s.theme)
    }

    pub fn of(want: Want, build: Arc<Build>, plan: &plan::Plan, kept: &Kept, theme: Color32) -> Order {
        let bed = super::beds::bed_of(&build, kept);
        let line = |w: Way, l: &plan::Lot| Listed {
            used: super::buy::for_what(&build, l).unwrap_or_default(),
            page: super::buy::link(l).unwrap_or_default(),
            way: w, name: l.name.clone(), qty: l.qty, parts: l.parts.clone(), stock: l.stock(), material: l.material.clone(), thick: l.thick.clone(), size: l.size };
        Order {
            want,
            tools: plan.tools.iter().map(|t| (t.name.to_string(), t.size.clone())).collect(),
            lots: plan.groups.iter().flat_map(|g| g.lots.iter().map(|l| line(g.way, l))).collect(),
            beds: plan::beds(&build, plan, bed, kept.color.is_some()),
            bed,
            one: kept.color.and_then(|k| plan::SPOOLS.get(k)).map(|c| crate::theme::hex(c.1)),
            theme,
            stl: kept.stl,
            made: Default::default(),
            build,
        }
    }

    /// "the sheet cut parts".
    pub fn says(&self) -> String {
        match &self.want {
            Want::All => "everything".into(),
            Want::Group(Way::Hardware) => "the shopping list".into(),
            Want::Group(w) => format!("the {} parts", if *w == Way::Printed { "3D printed".into() } else { w.title().to_lowercase() }),
            Want::Bed(k) => format!("bed {}", k + 1),
            Want::Part(id, f) => {
                let name = self.lots.iter().find(|l| l.parts.first() == Some(id)).map_or("the part".into(), |l| l.name.clone());
                if *f == Format::Drawing { format!("the drawing of {name}") } else { format!("{name} as {}", f.about().0) }
            }
            Want::Every(Format::Drawing) => "the drawings".into(),
            Want::Every(Format::Step) => "the whole design".into(),
            Want::Every(Format::ThreeMf) => if self.beds.len() == 1 { "the bed".into() } else { "the beds".into() },
            Want::Every(f) => format!("the {} files", f.about().0),
            Want::Again(v) if v.len() == 1 => "it".into(),
            Want::Again(v) => format!("{} files", v.len()),
        }
    }

    fn made(&self) -> &[(usize, &'static str, Copies)] {
        self.made.get_or_init(|| {
            let mut out = vec![];
            for (i, l) in self.lots.iter().enumerate().filter(|(_, l)| l.way != Way::Hardware) {
                for (pm, c) in kinds(&self.build, &l.name, &l.parts) {
                    if let Some(name) = l.parts.iter().find(|n| **n == pm.name) {
                        out.push((i, *name, c));
                    }
                }
            }
            // (Another lot made the same way may be called the same.)
            let called: Vec<(Way, String)> = out.iter().map(|m| (self.lots[m.0].way, m.2.name.to_lowercase())).collect();
            for (i, m) in out.iter_mut().enumerate() {
                if called.iter().enumerate().any(|(k, c)| k != i && *c == called[i]) {
                    m.2.name = pretty(m.1);
                }
            }
            out
        })
    }

    /// The files it takes.
    fn pieces(&self) -> Vec<Piece> {
        let beds = || (0..self.beds.len()).map(|k| Piece::Bed(k, self.stl));
        let of = |w: Way| self.made().iter().filter(move |m| self.lots[m.0].way == w);
        let flat = |n: &str| self.build.makings.iter().any(|m| m.part == n && matches!(m.flat, Some(Ok(_))));
        let group = |w: Way| -> Vec<Piece> {
            match w {
                Way::Printed => beds().collect(),
                Way::Hardware => vec![Piece::Hardware],
                _ => {
                    let mut out = vec![];
                    for m in of(w) {
                        if matches!(w, Way::Cut | Way::Bent) && flat(m.1) {
                            out.push(Piece::Part(m.1, Format::Dxf));
                        }
                        out.push(Piece::Part(m.1, Format::Step));
                    }
                    if w == Way::Machined {
                        out.push(Piece::Drawings(Some(w)));
                    }
                    out
                }
            }
        };
        match &self.want {
            Want::All => {
                let there = Way::ALL.into_iter().filter(|w| self.lots.iter().any(|l| l.way == *w));
                let mut out: Vec<Piece> = there.flat_map(group).collect();
                out.push(Piece::Whole);
                if !self.made().is_empty() {
                    out.push(Piece::Drawings(None));
                }
                out.push(Piece::List);
                out
            }
            Want::Group(w) => group(*w),
            Want::Bed(k) => vec![Piece::Bed(*k, self.stl)],
            Want::Part(id, Format::Drawing) => vec![Piece::Drawing(id)],
            Want::Part(id, f) => self.made().iter().filter(|m| self.lots[m.0].parts.first() == Some(id)).map(|m| Piece::Part(m.1, *f)).collect(),
            Want::Every(Format::ThreeMf) => (0..self.beds.len()).map(|k| Piece::Bed(k, false)).collect(),
            Want::Every(Format::Step) => vec![Piece::Whole],
            Want::Every(Format::Drawing) => vec![Piece::Drawings(None)],
            Want::Every(Format::Dxf) => self.made().iter().filter(|m| flat(m.1)).map(|m| Piece::Part(m.1, Format::Dxf)).collect(),
            Want::Every(Format::Stl) => self.made().iter().map(|m| Piece::Part(m.1, Format::Stl)).collect(),
            Want::Again(keys) => keys.iter().filter_map(|k| Piece::of_key(k)).collect(),
        }
    }

    /// Write it beside the design at `path`, each file in the folder of what it is for.
    pub fn write(&self, path: &Path) -> Result<Done, String> {
        if self.build.errors > 0 {
            let n = self.build.errors;
            return Err(format!("Not exported: the build has {n} error{}, so what failed would be missing. Fix it first.", if n == 1 { "" } else { "s" }));
        }
        let pieces = self.pieces();
        if pieces.is_empty() {
            return Err(self.nothing());
        }
        let dir = record::folder(path);
        let design = crate::export::name(self.build.design.as_ref(), path);
        let version = version(path);
        let made = crate::agent::unix_now();
        let mut files: Vec<Record> = vec![];
        for p in pieces {
            let (name, ext, mut rec) = self.about(p).ok_or("That is not in the design any more")?;
            (rec.design, rec.version, rec.made, rec.key) = (design.clone(), version.clone(), made, p.key());
            let note = rec.note();
            let data = record::put(ext, self.data(p, &note)?, &note);
            (rec.file, rec.bytes) = (format!("{}/{}.{ext}", rec.kind.title(), crate::export::clean(&name)), data.len() as u64);
            record::write(&dir, &rec.file, &data)?;
            files.push(rec);
        }
        // (There may be fewer beds than the last time.)
        let over = if matches!(self.want, Want::All | Want::Group(Way::Printed) | Want::Every(Format::ThreeMf)) { "bed/" } else { "" };
        record::keep(&dir, &files, over)?;
        let what = self.says();
        let what = match &self.want {
            Want::Again(v) if v.len() == 1 => files[0].title.clone(),
            _ => what[..1].to_uppercase() + &what[1..],
        };
        let many = files.len() > 1 && !matches!(self.want, Want::All | Want::Part(..));
        let mut said = format!("{what} {} exported", if many { "are" } else { "is" });
        if files.len() > 1 && !matches!(self.want, Want::Again(_)) {
            said += &format!(", {} files", files.len());
        }
        if self.want == Want::Every(Format::Dxf) {
            let not = self.unlaid();
            if !not.is_empty() {
                said += &format!(". Not {}", not.join("; "));
            }
        }
        Ok(Done { said, files })
    }

    /// Parts out of sheet that can't be laid flat, and why. (A sentence of the engine, its names as
    /// words.)
    fn unlaid(&self) -> Vec<String> {
        self.build.makings.iter().filter_map(|m| Some(format!("{}: {}", pretty(&m.part), m.flat.as_ref()?.as_ref().err()?.replace('`', "")))).collect()
    }

    fn nothing(&self) -> String {
        match &self.want {
            Want::Every(Format::Dxf) => match self.unlaid() {
                not if !not.is_empty() => format!("No flat pattern of {}", not.join("; ")),
                _ => "Nothing to export as DXF: no part is cut or bent from sheet. Ask the agent to make one that way.".into(),
            },
            Want::Every(Format::ThreeMf) => "Nothing to export as 3MF: no part is 3D printed.".into(),
            Want::Part(..) | Want::Again(_) => "That is not in the design any more".into(),
            _ => "Nothing to export: no part is made here".into(),
        }
    }

    /// What each file named by its key would depend on now. None: it is not in the design any more.
    pub fn stamps<'k>(&self, keys: impl Iterator<Item = &'k str>) -> std::collections::HashMap<String, Option<Stamp>> {
        keys.filter_map(|k| Some((k.to_string(), if k == crate::simulation::REPORT { Some(report_stamp(&self.build)) } else { self.about(Piece::of_key(k)?).map(|a| a.2.stamp) }))).collect()
    }

    /// What a file is called, what kind of file it is, and what it says of itself.
    fn about(&self, p: Piece) -> Option<(String, &'static str, Record)> {
        let fact = |k: &str, v: &str| (k.to_string(), v.to_string());
        let whole = || Stamp { shapes: self.made().iter().filter_map(|m| self.shape(m.1, &m.2.name, m.2.count, false)).collect(), also: vec![] };
        // How its material and colour go in a stamp, too.
        let looks = |stamp: &mut Stamp, parts: &[&str]| stamp.also.extend(parts.iter().filter_map(|n| self.lots.iter().find(|l| l.parts.contains(n))).map(|l| format!("{} · {}", l.name, l.stock)));
        Some(match p {
            Piece::Bed(k, stl) => {
                let bed = self.beds.get(k)?;
                let given = bed.material != plan::NO_MATERIAL;
                let color = self.bed_color(bed);
                let of: Vec<&str> = given.then_some(bed.material.as_str()).into_iter().chain(color).collect();
                let mut names: Vec<(&str, usize)> = vec![];
                for l in &bed.parts {
                    let name = self.lots.iter().find(|x| x.parts.contains(&l.part)).map_or(l.part, |x| x.name.as_str());
                    match names.iter_mut().find(|n| n.0 == name) {
                        Some(n) => n.1 += 1,
                        None => names.push((name, 1)),
                    }
                }
                let parts = names.iter().map(|(n, c)| if *c > 1 { format!("{n} ×{c}") } else { n.to_string() }).collect::<Vec<_>>().join(", ");
                let size = format!("{} × {} mm", num(self.bed[0]), num(self.bed[1]));
                let mut facts = vec![];
                facts.extend(given.then(|| fact("Material", &bed.material)));
                facts.extend(color.map(|c| fact("Color", c)));
                facts.extend([fact("Bed", &size), fact(if bed.parts.len() == 1 { "Part" } else { "Parts" }, &parts)]);
                let shapes = bed.parts.iter().filter_map(|l| self.shape(l.part, &pretty(l.part), 1, false)).collect();
                let name = std::iter::once(format!("Bed {}", k + 1)).chain(of.iter().map(|s| s.to_string())).collect::<Vec<_>>().join(" ");
                let also = of.iter().map(|s| s.to_string()).chain([size]).collect();
                let rec = Record { kind: Kind::Printed, title: format!("Bed {}", k + 1), note: of.join(", "), facts, stamp: Stamp { shapes, also }, ..Default::default() };
                (name, if stl { "stl" } else { "3mf" }, rec)
            }
            Piece::Part(part, f) => {
                let (lot, _, c) = self.made().iter().find(|m| m.1 == part)?;
                let l = &self.lots[*lot];
                let flat = self.build.makings.iter().find(|m| m.part == part).and_then(|m| m.flat.as_ref()?.as_ref().ok());
                if f == Format::Dxf && flat.is_none() {
                    return None;
                }
                let mut facts = vec![];
                facts.extend((l.material != plan::NO_MATERIAL && !l.material.is_empty()).then(|| fact("Material", &l.material)));
                facts.extend(l.thick.as_ref().map(|t| fact("Sheet", t)));
                facts.push(fact("Quantity", &c.count.to_string()));
                facts.push(match flat.filter(|_| f == Format::Dxf) {
                    Some(f) => fact("Size, flat", &format!("{} × {} mm", num(f.size.x), num(f.size.y))),
                    None => fact("Size", &format!("{} mm", size_text(l.size))),
                });
                let mut stamp = Stamp { shapes: self.shape(part, &c.name, c.count, false).into_iter().collect(), also: vec![] };
                if stamp.shapes.is_empty() {
                    return None;
                }
                stamp.also.push(l.stock.clone());
                // (The color goes only where the format has one.)
                if f != Format::Dxf && f != Format::Stl {
                    stamp.also.extend(self.own(part).map(color_word));
                }
                let name = if c.count > 1 { format!("{} x{}", c.name, c.count) } else { c.name.clone() };
                (name, f.ext(), Record { kind: Kind::of(l.way), title: c.name.clone(), note: stock(l), facts, stamp, ..Default::default() })
            }
            Piece::Drawing(id) => {
                let l = self.lots.iter().find(|l| l.parts.first() == Some(&id))?;
                let of: Vec<_> = self.made().iter().filter(|m| self.lots[m.0].parts.first() == Some(&id)).collect();
                let mut stamp = Stamp { shapes: of.iter().filter_map(|m| self.shape(m.1, &m.2.name, m.2.count, false)).collect(), also: vec![] };
                looks(&mut stamp, &[id]);
                let facts = vec![fact("Material", &l.stock.replace(" · ", ", ")), fact("Quantity", &l.qty.to_string()), fact("Size", &format!("{} mm", size_text(l.size)))];
                (format!("{} drawing", l.name), "pdf", Record { kind: Kind::of(l.way), title: format!("{} drawing", l.name), note: stock(l), facts, stamp, ..Default::default() })
            }
            Piece::Drawings(w) => {
                let of: Vec<_> = self.made().iter().filter(|m| w.is_none_or(|w| self.lots[m.0].way == w)).collect();
                if of.is_empty() {
                    return None;
                }
                let mut stamp = Stamp { shapes: of.iter().filter_map(|m| self.shape(m.1, &m.2.name, m.2.count, false)).collect(), also: vec![] };
                looks(&mut stamp, &of.iter().map(|m| m.1).collect::<Vec<_>>());
                let title = w.map_or("All drawings".to_string(), |w| format!("{} drawings", w.title()));
                let note = super::parts_word(of.len() as u32);
                (title.clone(), "pdf", Record { kind: w.map_or(Kind::Drawings, Kind::of), title, note: note.clone(), facts: vec![fact("Shows", &note), fact("Paper", "A4")], stamp, ..Default::default() })
            }
            Piece::Whole => {
                let model = self.build.model.as_ref()?;
                let there: Vec<_> = model.parts.iter().filter(|p| !p.outside() && p.body.is_some()).collect();
                if there.is_empty() {
                    return None;
                }
                let shapes = there.iter().filter_map(|p| self.shape(&p.name, &pretty(&p.name), 1, true)).collect();
                let also = there.iter().map(|p| format!("{} {}", p.name, self.own(&p.name).map(color_word).unwrap_or_default())).collect();
                let note = super::parts_word(there.len() as u32);
                ("Assembly".into(), "step", Record { kind: Kind::Whole, title: "Assembly".into(), note: note.clone(), facts: vec![fact("Holds", &note), fact("Units", "Millimeters")], stamp: Stamp { shapes, also }, ..Default::default() })
            }
            Piece::List | Piece::Hardware => {
                let all = p == Piece::List;
                let of: Vec<_> = self.lots.iter().filter(|l| all || l.way == Way::Hardware).collect();
                if of.is_empty() {
                    return None;
                }
                let n: u32 = of.iter().map(|l| l.qty).sum();
                let title = if all { "Parts list" } else { "Shopping list" };
                let note = format!("{} item{}", of.len(), if of.len() == 1 { "" } else { "s" });
                let facts = vec![fact("Items", &of.len().to_string()), fact("Pieces", &n.to_string())];
                let mut stamp = if all { whole() } else { Stamp::default() };
                stamp.also = of.iter().map(|l| format!("{} × {} {}", l.qty, l.name, [&l.stock, &l.used, &l.page].map(|s| s.as_str()).join(" ").trim_end())).collect();
                if !all {
                    stamp.also.extend(self.tools.iter().map(|(name, size)| format!("{name} {size}")));
                }
                (title.into(), "csv", Record { kind: if all { Kind::Whole } else { Kind::Hardware }, title: title.into(), note, facts, stamp, ..Default::default() })
            }
        })
    }

    fn shape(&self, part: &str, name: &str, count: usize, placed: bool) -> Option<Shape> {
        shape(&self.build, part, name, count, placed)
    }

    /// What is in a file. (A PDF has its `note` written with it.)
    fn data(&self, p: Piece, note: &str) -> Result<Vec<u8>, String> {
        let model = self.build.model.as_ref().ok_or("The design has not built yet")?;
        let gone = || "That is not in the design any more".to_string();
        let drawn = |of: &dyn Fn(&(usize, &'static str, Copies)) -> bool, title: &str| {
            let parts: Vec<_> = self.made().iter().filter(|m| of(m)).filter_map(|m| Some((self.part(m.1).filter(|p| p.body.is_some())?, Some(m.2.clone())))).collect();
            ploceus_drawing::to_pdf_with(&sheets(model, &parts), title, Some(note))
        };
        Ok(match p {
            Piece::Bed(k, stl) => self.bed_file(k, stl).ok_or_else(gone)?,
            Piece::Part(part, f) => {
                let (lot, _, c) = self.made().iter().find(|m| m.1 == part).ok_or_else(gone)?;
                self.part_file(part, &self.lots[*lot], c, f)?
            }
            Piece::Drawing(id) => {
                let name = &self.lots.iter().find(|l| l.parts.first() == Some(&id)).ok_or_else(gone)?.name;
                drawn(&|m| self.lots[m.0].parts.first() == Some(&id), name)
            }
            Piece::Drawings(None) => drawn(&|_| true, "Drawings"),
            Piece::Drawings(Some(w)) => drawn(&|m| self.lots[m.0].way == w, &format!("{} parts", w.title())),
            Piece::Whole => {
                // (What it goes on or is for is not part of it.)
                let parts: Vec<StepPart> =
                    model.parts.iter().filter(|p| !p.outside()).filter_map(|p| Some(StepPart { name: &p.name, body: p.body.as_ref()?, colour: Some(self.color(&p.name)) })).collect();
                let mut data = vec![];
                write_step(self.build.design.as_ref().map_or("assembly", |d| d.0.as_str()), &parts, &mut data).map_err(|e| format!("Cannot write the assembly: {e}"))?;
                data
            }
            Piece::List => self.list().into_bytes(),
            Piece::Hardware => self.hardware().into_bytes(),
        })
    }

    fn part(&self, name: &str) -> Option<&PartModel> {
        self.build.model.as_ref()?.parts.iter().find(|p| p.name == name)
    }

    fn color(&self, name: &str) -> [f64; 3] {
        // (A bought one is as it looks: steel, brass.)
        let c = self.own(name).or_else(|| self.build.part(name)?.look.first().copied()).unwrap_or(self.theme);
        [c.r(), c.g(), c.b()].map(|v| v as f64 / 255.0)
    }

    /// The colour a part was given. (The app's own of the design goes by where that is: a file is
    /// not out of date for having been moved.)
    fn own(&self, name: &str) -> Option<Color32> {
        self.one.filter(|_| self.lots.iter().any(|l| l.way == Way::Printed && l.parts.contains(&name))).or_else(|| self.build.part(name)?.color)
    }

    /// A bed's parts as they lie on it, its near left corner at the origin.
    fn bed_file(&self, k: usize, stl: bool) -> Option<Vec<u8>> {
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
        if stl {
            let mut all = Mesh::default();
            for (_, m) in meshes {
                let from = all.positions.len() as u32;
                all.positions.extend(m.positions);
                all.triangles.extend(m.triangles.iter().map(|t| t.map(|i| i + from)));
                all.tri_face.extend(m.tri_face);
            }
            ploceus_kernel::stl::write_stl(&all, &format!("bed {}", k + 1), &mut out).ok()?;
            return Some(out);
        }
        let parts: Vec<ThreeMfPart> = meshes.iter().map(|(name, mesh)| ThreeMfPart { name, mesh, colour: self.color(name) }).collect();
        let given = bed.material != plan::NO_MATERIAL;
        write_3mf_with(&parts, &if given { vec![bed.material.as_str(); parts.len()] } else { vec![] }, &mut out).ok()?;
        Some(out)
    }

    fn bed_color(&self, b: &Bed) -> Option<&'static str> {
        self.one.or(b.color).map(color_name)
    }

    /// One part by itself.
    fn part_file(&self, part: &str, l: &Listed, c: &Copies, f: Format) -> Result<Vec<u8>, String> {
        let pm = self.part(part).ok_or("That part is not there any more")?;
        let name = &c.name;
        let body = pm.body.as_ref().ok_or_else(|| format!("{name} did not build"))?;
        let bad = |e: std::io::Error| format!("Cannot write {name}: {e}");
        let mut data = vec![];
        match f {
            Format::Step => write_step(&pm.name, &[StepPart { name: &pm.name, body, colour: Some(self.color(&pm.name)) }], &mut data).map_err(bad)?,
            Format::Dxf => {
                let flat = self.build.makings.iter().find(|m| m.part == pm.name).and_then(|m| m.flat.as_ref()).ok_or_else(|| format!("{name} is not cut from sheet"))?;
                let inches = self.build.model.as_ref().is_some_and(|m| m.inches);
                data = ploceus_drawing::to_dxf(flat.as_ref().map_err(|e| format!("No flat pattern of {name}: {}", e.replace('`', "")))?, inches).into();
            }
            Format::ThreeMf | Format::Stl => {
                // On the side it prints on, its near left corner at the origin.
                let rot = self.build.prints.iter().find(|x| x.part == pm.name).map_or(Rot::IDENTITY, |x| x.rot());
                let mut m = self.mesh(pm, &rot).ok_or_else(|| format!("{name} did not build"))?;
                let low = m.positions.iter().fold(v3(f64::MAX, f64::MAX, f64::MAX), |a, p| v3(a.x.min(p.x), a.y.min(p.y), a.z.min(p.z)));
                m.positions.iter_mut().for_each(|p| *p = *p - low);
                if f == Format::Stl {
                    ploceus_kernel::stl::write_stl(&m, name, &mut data).map_err(bad)?;
                } else {
                    write_3mf_with(&[ThreeMfPart { name: &pm.name, mesh: &m, colour: self.color(&pm.name) }], &[l.stock.as_str()], &mut data).map_err(bad)?;
                }
            }
            Format::Drawing => return Err(format!("{name} has a drawing of its own")),
        }
        Ok(data)
    }

    /// A part as it is printed, turned.
    fn mesh(&self, pm: &PartModel, rot: &Rot) -> Option<Mesh> {
        // (A part with a lattice core carries it in its mesh.)
        let mut m = ploceus_eval::infill::with_core(pm, tessellate_clean(pm.body.as_ref()?, &PRINT_MESH), 4_000_000);
        m.positions.iter_mut().for_each(|p| *p = rot.apply(*p));
        Some(m)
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
        let mut out = "Quantity,Item,Size,For,Link\n".to_string();
        for l in self.lots.iter().filter(|l| l.way == Way::Hardware) {
            out += &format!("{},{},{},{},{}\n", l.qty, cell(&l.name), cell(&l.stock), cell(&l.used), cell(&l.page));
        }
        for (name, size) in &self.tools {
            out += &format!("1,{},{},Tool,\n", cell(name), cell(size));
        }
        out
    }
}

/// A part in figures, `placed` where it stands in the design.
fn shape(b: &Build, part: &str, name: &str, count: usize, placed: bool) -> Option<Shape> {
    let (body, p) = (b.model.as_ref()?.parts.iter().find(|p| p.name == part)?.body.as_ref()?, b.part(part)?);
    let (lo, hi) = body.bounds()?;
    let n = body.vertices.len().max(1) as f64;
    let of = |f: &dyn Fn(Vec3) -> f64| body.vertices.iter().map(|v| f(v.point - lo)).sum::<f64>() / n;
    let mut sum = vec![p.volume, p.faces.iter().map(|f| f.area).sum(), p.faces.len() as f64];
    sum.extend([of(&|v| v.x), of(&|v| v.y), of(&|v| v.z), of(&|v| v.x * v.x), of(&|v| v.y * v.y), of(&|v| v.z * v.z)]);
    if placed {
        sum.extend([lo.x, lo.y, lo.z]);
    }
    let d = hi - lo;
    Some(Shape { name: name.into(), count, size: [d.x, d.y, d.z], sum })
}

/// What a checks report depends on: every part, where it is, and how each check comes out.
pub fn report_stamp(b: &Build) -> Stamp {
    let shapes = b.model.iter().flat_map(|m| &m.parts).filter_map(|p| shape(b, &p.name, &pretty(&p.name), 1, true)).collect();
    let how = |c: &crate::real::Check| match c.pass {
        Some(true) => "passed",
        Some(false) => "failed",
        None => "not settled",
    };
    Stamp { shapes, also: b.checks.iter().map(|c| format!("{} {}", c.text, how(c))).collect() }
}

/// The version of the design there is, if it has any: its first line, and its id for short.
pub fn version(path: &Path) -> Option<(String, String)> {
    let v = crate::vcs::log(path.parent()?, 1).ok()?.into_iter().next()?;
    Some((v.summary, v.id.chars().take(7).collect()))
}

fn color_word(c: Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

/// What a part is of, for the line under its file's name.
fn stock(l: &Listed) -> String {
    if l.stock == plan::NO_MATERIAL { String::new() } else { l.stock.replace(" · ", ", ") }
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
        let mut kept = Kept::default();
        (kept.stl, kept.color, kept.bed) = (stl, one.then_some(0), Some([180.0, 180.0]));
        Order::of(want, Arc::new(b), &p, &kept, Color32::GRAY)
    }

    #[test]
    fn everything_has_its_files_and_they_say_what_they_are() {
        let o = order(Want::All, false, false);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("unicorn.weave");
        let done = o.write(&path).unwrap();
        assert_eq!(done.said, format!("Everything is exported, {} files", done.files.len()));
        let names: Vec<&str> = done.files.iter().map(|f| f.file.as_str()).collect();
        for want in [
            "3D printed/Bed 1 PLA Pearl white.3mf",
            "3D printed/Bed 3 Photopolymer resin Marigold.3mf",
            "Sheet cut/Leg x4.step",
            "Sheet cut/Leg x4.dxf",
            "Sheet bent/Drive plate.step",
            "Machined/Side gear x2.step",
            "Machined/Machined drawings.pdf",
            "Cast/Drive gear.step",
            "Hardware/Shopping list.csv",
            "Drawings/All drawings.pdf",
            "Whole design/Assembly.step",
            "Whole design/Parts list.csv",
        ] {
            assert!(names.contains(&want), "{want} in {names:#?}");
        }
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len());
        // The whole model has every part that built, each once.
        let exports = record::folder(&path);
        let step = std::fs::read_to_string(exports.join("Whole design/Assembly.step")).unwrap();
        let made = o.build.model.as_ref().unwrap().parts.iter().filter(|p| !p.outside() && p.body.is_some()).count();
        assert_eq!(step.matches("MANIFOLD_SOLID_BREP(").count().max(step.matches("BREP_WITH_VOIDS(").count()), made);
        assert!(o.list().contains("Sheet cut,4,Leg,Birch plywood · 5 mm,"), "{}", o.list());
        assert!(o.hardware().contains("2,Hex head bolt,\"M4 × 70 mm, part threaded\""), "{}", o.hardware());
        // Without the index each still says the same of itself, but for the lists, which can't.
        let with: Vec<_> = record::scan(&exports, &[]).into_iter().map(|e| e.rec).collect();
        std::fs::remove_file(exports.join("exports.json")).unwrap();
        for (a, b) in with.iter().zip(record::scan(&exports, &[])) {
            assert!(*a == b.rec || a.file.ends_with(".csv"), "{}", a.file);
        }
        // A STEP file with its record is still one that can be read.
        let leg = std::fs::read_to_string(exports.join("Sheet cut/Leg x4.step")).unwrap();
        assert!(leg.contains("ploceus:record"));
        assert_eq!(ploceus_kernel::step_read::read_step(&leg).unwrap().solids, 1);
        // Each can be made again by its key, and is as the design is.
        let now = o.stamps(done.files.iter().map(|f| f.key.as_str()));
        for f in &done.files {
            assert_eq!(f.stamp.against(now[&f.key].as_ref().unwrap()), record::Stand::Fresh, "{}", f.file);
        }
    }

    #[test]
    fn a_change_shows_in_the_files_it_is_in() {
        let src = "design d\npart leg material PLA {\n  b = box(LONG, 10, h: 5)\n  h = cut hole(d: 3) on b.top through\n}\npart foot material PLA {\n  b = box(9, 9, h: 5) at {x: 90}\n}\n";
        let of = |long: &str| {
            let b = Arc::new(crate::real::build(&src.replace("LONG", long), Path::new("/x/d.weave")));
            assert_eq!(b.errors, 0, "{}", b.digest);
            let p = plan::make(&b).unwrap();
            Order::of(Want::All, b, &p, &Kept::default(), Color32::GRAY)
        };
        let (was, is) = (of("40"), of("44"));
        let stand = |p: Piece| was.about(p).unwrap().2.stamp.against(&is.about(p).unwrap().2.stamp);
        assert_eq!(stand(Piece::Part("foot", Format::Stl)), record::Stand::Fresh);
        for p in [Piece::Part("leg", Format::Stl), Piece::Bed(0, false), Piece::Drawings(None)] {
            assert_eq!(stand(p), record::Stand::Old("Leg has changed since".into(), "It was 40 × 10 × 5 mm, and is 44 × 10 × 5 mm now.".into()), "{p:?}");
        }
        assert!(is.about(Piece::Bed(7, false)).is_none() && is.about(Piece::Hardware).is_none());
    }

    #[test]
    fn a_part_is_written_by_itself_as_what_suits_it() {
        let o = order(Want::All, false, false);
        let lot = |n: &str| o.lots.iter().find(|l| l.name == n).unwrap();
        let give = |n: &str| formats(&o.build, lot(n).way, &lot(n).parts);
        assert_eq!(give("Body"), [Format::ThreeMf, Format::Stl, Format::Step, Format::Drawing]);
        assert_eq!(give("Leg"), [Format::Dxf, Format::Step, Format::Drawing]);
        assert_eq!(give("Side gear"), [Format::Step, Format::Drawing]);
        // Everything offered can be written, and its key says what it is.
        for (lot, part, _) in o.made() {
            let l = &o.lots[*lot];
            for f in formats(&o.build, l.way, &l.parts) {
                let p = if f == Format::Drawing { Piece::Drawing(l.parts[0]) } else { Piece::Part(part, f) };
                assert!(o.about(p).is_some() && o.data(p, "").unwrap().len() > 200, "{} {f:?}", l.name);
                assert_eq!(Piece::of_key(&p.key()), Some(p));
            }
        }
        for p in [Piece::Bed(3, true), Piece::Bed(0, false), Piece::Drawings(None), Piece::Drawings(Some(Way::Machined)), Piece::Whole, Piece::List, Piece::Hardware] {
            assert_eq!(Piece::of_key(&p.key()), Some(p));
        }
        assert_eq!(Piece::of_key("report/checks"), None);
        let gear = lot("Side gear").parts[0];
        let sheets = drawing(&o.build, "Side gear", &lot("Side gear").parts);
        let says = |w: &str| sheets[0].items.iter().any(|i| matches!(i, ploceus_drawing::Item::Text { s, .. } if s == w));
        assert!(sheets.len() == 1 && says("Side gear") && says("QUANTITY") && says("2"));
        let dir = tempfile::tempdir().unwrap();
        let done = Order { want: Want::Part(gear, Format::Drawing), ..o }.write(&dir.path().join("unicorn.weave")).unwrap();
        assert_eq!((done.said.as_str(), done.files[0].file.as_str()), ("The drawing of Side gear is exported", "Machined/Side gear drawing.pdf"));
    }

    #[test]
    fn a_bed_is_written_where_its_parts_lie() {
        let o = order(Want::Bed(0), true, true);
        assert_eq!(o.about(Piece::Bed(0, true)).unwrap().0, "Bed 1 PLA Pearl white");
        let data = o.bed_file(0, true).unwrap();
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
