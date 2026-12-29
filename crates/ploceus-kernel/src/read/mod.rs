//! CAD files of every kind Ploceus reads, as solids: STEP, and what is turned into the same
//! shapes on the way (IGES, OpenCascade's BREP, FreeCAD's own files), meshes (STL, OBJ, 3MF,
//! PLY, AMF) and flat outlines (DXF) given a thickness.

mod brep;
mod dxf;
pub mod facets;
mod fcstd;
mod geo;
mod iges;
mod mesh;
mod p21;
mod xml;
mod zip;

use crate::step_read::{Imported, ImportedSolid, Skipped};
use crate::text::append;
use crate::topo::{Body, Tag};
use crate::{FaultKind, KernelError};
use facets::Soup;
use ploceus_geom::{Frame, Vec3};

type R<T> = Result<T, KernelError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Step,
    Iges,
    Brep,
    FreeCad,
    Dxf,
    Stl,
    Obj,
    ThreeMf,
    Ply,
    Amf,
}

impl Format {
    /// The endings of the files it reads, without the dot; the first is the usual one.
    pub const ENDINGS: &[(Format, &[&str])] = &[
        (Format::Step, &["step", "stp", "p21", "stpz"]),
        (Format::Iges, &["igs", "iges"]),
        (Format::Brep, &["brep", "brp"]),
        (Format::FreeCad, &["fcstd"]),
        (Format::Dxf, &["dxf"]),
        (Format::Stl, &["stl"]),
        (Format::ThreeMf, &["3mf"]),
        (Format::Obj, &["obj"]),
        (Format::Ply, &["ply"]),
        (Format::Amf, &["amf"]),
    ];

    /// What a file is, by its name.
    pub fn of(file: &str) -> Option<Format> {
        let (_, end) = file.rsplit_once('.')?;
        Self::ENDINGS.iter().find(|(_, l)| l.iter().any(|e| e.eq_ignore_ascii_case(end))).map(|x| x.0)
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::Step => "STEP",
            Format::Iges => "IGES",
            Format::Brep => "BREP",
            Format::FreeCad => "FreeCAD",
            Format::Dxf => "DXF",
            Format::Stl => "STL",
            Format::Obj => "OBJ",
            Format::ThreeMf => "3MF",
            Format::Ply => "PLY",
            Format::Amf => "AMF",
        }
    }

    /// Triangles, not the shapes they stand for.
    pub fn is_mesh(self) -> bool {
        matches!(self, Format::Stl | Format::Obj | Format::ThreeMf | Format::Ply | Format::Amf)
    }

    /// An outline, a solid only once it has a thickness.
    pub fn is_flat(self) -> bool {
        self == Format::Dxf
    }

    /// The file does not say what its numbers are: they are taken as millimetres.
    pub fn unitless(self) -> bool {
        matches!(self, Format::Stl | Format::Obj | Format::Ply)
    }
}

/// What a file leaves open.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asked {
    /// Millimetres in one of the file's units, where it does not say (1 when not given).
    pub unit: Option<f64>,
    /// How thick (mm) a flat outline is.
    pub thick: Option<f64>,
}

/// Read a file's solids, in millimetres, each where the file puts it.
pub fn read(kind: Format, bytes: &[u8], asked: &Asked) -> R<Imported> {
    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match kind {
        Format::Step => step(bytes),
        Format::Iges => iges::pieces(bytes).and_then(solids),
        Format::Brep => brep::pieces(&String::from_utf8_lossy(bytes)).and_then(solids),
        Format::FreeCad => fcstd::pieces(bytes).and_then(solids),
        Format::Dxf => dxf::pieces(&String::from_utf8_lossy(bytes), asked.unit, asked.thick).and_then(solids),
        Format::Stl => meshes(mesh::stl(bytes)?, kind, asked),
        Format::Obj => meshes(mesh::obj(bytes)?, kind, asked),
        Format::ThreeMf => meshes(mesh::three_mf(bytes)?, kind, asked),
        Format::Ply => meshes(mesh::ply(bytes)?, kind, asked),
        Format::Amf => meshes(mesh::amf(bytes)?, kind, asked),
    }))
    .unwrap_or_else(|_| Err(KernelError::new(format!("something in the {} file stopped its reader", kind.name())).kind(FaultKind::Unreadable)));
    // (The STEP reader says so itself.)
    if kind == Format::Step { made } else { made.map_err(|e| e.within(crate::FaultOp::Import)) }
}

/// A mesh file's objects as they are, to look at: nothing is made of their triangles.
pub fn triangles(kind: Format, bytes: &[u8]) -> R<Vec<Soup>> {
    match kind {
        Format::Stl => mesh::stl(bytes),
        Format::Obj => mesh::obj(bytes),
        Format::ThreeMf => mesh::three_mf(bytes),
        Format::Ply => mesh::ply(bytes),
        Format::Amf => mesh::amf(bytes),
        _ => Err(KernelError::new(format!("a {} file has no triangles", kind.name())).kind(FaultKind::Unreadable)),
    }
}

fn step(bytes: &[u8]) -> R<Imported> {
    if zip::is(bytes) {
        let inside = zip::Zip::new(bytes).and_then(|z| {
            let n = z.names().find(|n| matches!(Format::of(n), Some(Format::Step)))?.to_string();
            z.get(&n)
        });
        return match inside {
            Some(b) => crate::step_read::read_step(&String::from_utf8_lossy(&b)),
            None => Err(KernelError::new("the packed STEP file has none in it").kind(FaultKind::Unreadable)),
        };
    }
    crate::step_read::read_step(&String::from_utf8_lossy(bytes))
}

/// Solids of one shape, on their way through the STEP reader.
struct Piece {
    /// As a STEP file, or why it is not one.
    text: R<String>,
    /// Everywhere it is.
    places: Vec<Frame>,
    /// Faces that only happened to close: what is inside another one is a hollow of it.
    loose: Option<usize>,
    name: String,
    within: Vec<String>,
    colour: Option<[f64; 3]>,
    /// What was left out around it.
    note: Option<String>,
    /// Where the object it is of was first met, and how many of the places are that one's.
    from: Frame,
    first: usize,
}

impl Default for Piece {
    fn default() -> Self {
        Piece { text: Ok(String::new()), places: vec![], loose: None, name: String::new(), within: vec![], colour: None, note: None, from: Frame::WORLD, first: 0 }
    }
}

fn solids(pieces: Vec<Piece>) -> R<Imported> {
    let made = crate::par::map(&pieces, |p| p.text.as_ref().map_err(Clone::clone).and_then(|t| crate::step_read::read_step(t)));
    let mut out = Imported { body: Body::default(), solids: 0, names: vec![], healed: vec![], colours: vec![], parts: vec![], skipped: vec![] };
    let mut made: Vec<Option<R<Imported>>> = made.into_iter().map(Some).collect();
    hollow(&pieces, &mut made);
    for (p, made) in pieces.iter().zip(made) {
        let Some(made) = made else { continue };
        let made = match made {
            Err(e) if crate::budget::spent() => return Err(e),
            Err(e) => {
                // (Its instances are of a file no one has seen.)
                let why = KernelError { message: plain(&e.message), ..e };
                for _ in &p.places {
                    out.skipped.push(Skipped { number: out.parts.len() + out.skipped.len() + 1, name: p.name.clone(), why: why.clone() });
                }
                continue;
            }
            Ok(m) => m,
        };
        if !p.name.is_empty() {
            out.names.push(p.name.clone());
        }
        let mut healed: Vec<String> = made.healed.iter().filter(|h| !(p.loose.is_some() && (h.contains("surface model") || h.contains("orientation disagreed") || h.contains("wound against")))).map(|h| plain(h)).chain(p.note.clone()).collect();
        out.healed.extend(healed.iter().cloned());
        let shape = out.parts.last().map_or(0, |p| p.shape + 1);
        for at in &p.places {
            for (k, s) in made.parts.iter().enumerate() {
                out.parts.push(ImportedSolid {
                    number: out.parts.len() + out.skipped.len() + 1,
                    shape: shape + k,
                    within: p.within.clone(),
                    name: p.name.clone(),
                    body: if *at == Frame::WORLD { s.body.clone() } else { s.body.placed(at) },
                    colour: p.colour,
                    healed: std::mem::take(&mut healed),
                    ..Default::default()
                });
            }
        }
    }
    joined(out)
}

/// Surfaces that closed inside another one: the hollows of it, not solids of their own.
fn hollow(pieces: &[Piece], made: &mut [Option<R<Imported>>]) {
    let one = |i: usize, made: &[Option<R<Imported>>]| match (&pieces[i], &made[i]) {
        (p, Some(Ok(m))) if p.loose.is_some() && m.parts.len() == 1 => Some(m.parts[0].body.clone()),
        _ => None,
    };
    let all: Vec<(usize, Body)> = (0..pieces.len()).filter_map(|i| Some((i, one(i, made)?))).collect();
    if all.len() < 2 {
        return;
    }
    let boxes: Vec<(Vec3, Vec3)> = all.iter().map(|(_, b)| b.bounds().unwrap_or((Vec3::ZERO, Vec3::ZERO))).collect();
    let within = |a: usize, b: usize| {
        let ((al, ah), (bl, bh)) = (boxes[a], boxes[b]);
        let near = bl.max(al).distance(al) < 1e-6 && bh.min(ah).distance(ah) < 1e-6;
        // (Most of its corners: one may lie on the other's surface.)
        let inside = || {
            let vs = &all[a].1.vertices;
            let some: Vec<Vec3> = (0..9).map(|i| vs[i * vs.len() / 9].point).collect();
            let dir = Vec3 { x: 0.5341, y: 0.2917, z: 0.7935 }.normalized();
            some.iter().filter(|p| crate::query::ray_hits(&all[b].1, **p, dir).len() % 2 == 1).count() > 4
        };
        a != b && near && inside()
    };
    let volumes: Vec<f64> = all.iter().map(|(_, b)| crate::mass_props(b).volume).collect();
    // What each is in, from the inside out.
    let around: Vec<Vec<usize>> = (0..all.len())
        .map(|a| {
            let mut o: Vec<usize> = (0..all.len()).filter(|&b| volumes[b] > volumes[a] && within(a, b)).collect();
            o.sort_by(|a, b| volumes[*a].total_cmp(&volumes[*b]));
            o
        })
        .collect();
    for a in 0..all.len() {
        if around[a].len() % 2 == 0 {
            continue;
        }
        // A hollow's faces look into it, so by itself it reads as a solid inside out. One the
        // right way round is a part within the other (a pin in its plastic); where the file's
        // faces do not agree on a way, what is in one group with it is a hollow.
        let said = |i: usize, what: &str| matches!(&made[all[i].0], Some(Ok(m)) if m.healed.iter().any(|h| h.contains(what)));
        let unsure = said(a, "orientation disagreed") || said(around[a][0], "orientation disagreed") || said(around[a][0], "inside out");
        if !(if unsure { pieces[all[a].0].loose == pieces[all[around[a][0]].0].loose } else { said(a, "inside out") }) {
            continue;
        }
        let mut b = all[a].1.clone();
        for f in 0..b.faces.len() {
            crate::step_heal::flip_face(&mut b, crate::topo::FaceId(f as u32));
        }
        if let Some(Some(Ok(o))) = made.get_mut(all[around[a][0]].0) {
            append(&mut o.parts[0].body, &b);
            if unsure {
                o.healed.push("a closed surface inside another read as a hollow in it, not as a part of its own".into());
            }
            for (i, f) in o.parts[0].body.faces.iter_mut().enumerate() {
                f.tag = Tag::new("import", &format!("face({})", i + 1));
            }
            made[all[a].0] = None;
        }
    }
}

/// A message without the numbers of the STEP file made on the way (`#12`, `(#3, #4)`).
fn plain(m: &str) -> String {
    let mut out = String::new();
    let mut rest = m;
    while let Some(i) = rest.find('#') {
        let n = rest[i + 1..].bytes().take_while(u8::is_ascii_digit).count();
        out.push_str(&rest[..i]);
        rest = &rest[i + 1 + n..];
        if n == 0 {
            out.push('#');
        }
    }
    out += rest;
    out.replace(", …)", ")").replace(" (, , )", "").replace(" (, )", "").replace(" ()", "").replace("the STEP file", "the file").replace("  ", " ")
}

fn meshes(soups: Vec<Soup>, kind: Format, asked: &Asked) -> R<Imported> {
    let unit = asked.unit.filter(|_| kind.unitless()).unwrap_or(1.0);
    let made = soups.into_iter().map(|mut s| {
        s.points.iter_mut().for_each(|p| *p = *p * unit);
        let found = facets::solids(&s);
        (s.name, s.colour, found)
    });
    gathered(made)
}

/// What was read piece by piece as one file: each piece's name, colour and solids. The ones
/// that could not be read are left out and said, unless that is all of them.
fn gathered(pieces: impl Iterator<Item = (String, Option<[f64; 3]>, R<(Vec<Body>, Vec<String>)>)>) -> R<Imported> {
    let mut out = Imported { body: Body::default(), solids: 0, names: vec![], healed: vec![], colours: vec![], parts: vec![], skipped: vec![] };
    for (name, colour, found) in pieces {
        let number = |o: &Imported| o.parts.len() + o.skipped.len() + 1;
        match found {
            Err(e) if crate::budget::spent() => return Err(e),
            Err(why) => out.skipped.push(Skipped { number: number(&out), name, why }),
            Ok((bodies, mut healed)) => {
                if !name.is_empty() {
                    out.names.push(name.clone());
                }
                out.healed.extend(healed.iter().cloned());
                for body in bodies {
                    let (number, shape) = (number(&out), out.parts.len());
                    out.parts.push(ImportedSolid { number, shape, name: name.clone(), body, colour, healed: std::mem::take(&mut healed), ..Default::default() });
                }
            }
        }
    }
    joined(out)
}

/// With its solids as one body.
fn joined(mut out: Imported) -> R<Imported> {
    if out.parts.is_empty() {
        return Err(out.skipped.into_iter().next().map_or_else(|| KernelError::new("the file has no solids in it").kind(FaultKind::NoSolids), |s| s.why));
    }
    for p in &out.parts {
        append(&mut out.body, &p.body);
    }
    if out.parts.len() > 1 {
        for (i, f) in out.body.faces.iter_mut().enumerate() {
            f.tag = Tag::new("import", &format!("face({})", i + 1));
        }
    }
    out.solids = out.parts.len();
    out.colours = out.parts.iter().map(|p| p.colour).collect();
    out.healed.dedup();
    Ok(out)
}
