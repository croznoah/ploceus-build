//! STEP import (ISO 10303-21; AP203, AP214 and AP242 B-rep solids) into a `Body`.
//!
//! The mirror of `step.rs`: MANIFOLD_SOLID_BREP, BREP_WITH_VOIDS and FACETED_BREP solids,
//! bounded by ADVANCED_FACEs (or FACE_SURFACEs) on PLANE, CYLINDRICAL_SURFACE,
//! CONICAL_SURFACE, SPHERICAL_SURFACE, TOROIDAL_SURFACE and B_SPLINE_SURFACE_WITH_KNOTS
//! (rational too; SURFACE_OF_LINEAR_EXTRUSION and SURFACE_OF_REVOLUTION become exact NURBS),
//! edges on LINE, CIRCLE, ELLIPSE (an exact rational spline), POLYLINE and
//! B_SPLINE_CURVE_WITH_KNOTS (rational too), with SURFACE_CURVE, SEAM_CURVE and
//! TRIMMED_CURVE read through to their 3D curve. Units come from the representation's
//! context (millimetres, metres, inches; radians or degrees); assemblies are put together
//! through their placements (REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION and MAPPED_ITEM).
//!
//! Pcurves are not read: each coedge gets the exact pcurve of its 3D curve on the face's
//! surface, chained round its loop so the periodic branches agree. Anything a solid uses
//! that is not in the list above is refused by name.

use ploceus_geom::math::Math;
use crate::KernelError;
use crate::check::{check, loop_uv_area};
use crate::text::append;
use crate::topo::{Body, EdgeId, FaceId, ShellId, SurfId, Tag, VertexId};
use ploceus_geom::nurbs::{arc_nurbs, clamped_knots};
use ploceus_geom::{Curve, Frame, PCurve, SplineCurve, SplineSurface, Surface, Track, Vec2, Vec3, v2, v3};
use std::cell::RefCell;
use std::collections::HashMap;
use crate::step_heal::{Heals, Kind};
use crate::step_fit;

/// The highest spline degree read (higher ones are refitted at degree 5 within `FIT_TOL`).
const MAX_READ_DEG: usize = 25;
/// How far a refitted spline may stray from the file's (mm).
const FIT_TOL: f64 = 1e-6;
/// The largest gap between an edge's curve and its vertices that is mended (mm): CAD
/// exporters' tolerances are normally far below this; anything larger is refused.
const MAX_GAP: f64 = 0.02;
/// The largest gap mended on an edge long enough that it hardly bends it (`LONG_GAP_PART` of
/// its length), and the furthest an edge may be off its face: exporters do write such files
/// (0.028 mm between a line and its corner, 0.0501 mm between an edge and its ball).
const LONG_GAP: f64 = 0.06;
const LONG_GAP_PART: f64 = 0.02;
use crate::profile::{Profile, ProfileLoop, Seg};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

// ---------------------------------------------------------------------------------------
// Part 21 parsing

#[derive(Clone, Debug)]
enum P<'a> {
    Ref(u32),
    Num(f64),
    Str(&'a str),
    Enum(&'a str),
    List(Vec<P<'a>>),
    /// A typed value, `LENGTH_MEASURE(2.)`: its type and arguments.
    #[allow(dead_code)]
    Typed(&'a str, Vec<P<'a>>),
    Null,
}

/// One instance: its entity types and their arguments (one pair unless complex).
#[derive(Clone, Debug)]
struct Ent<'a> {
    parts: Vec<(&'a str, Vec<P<'a>>)>,
}

impl<'a> Ent<'a> {
    fn name(&self) -> &'a str {
        if self.parts.len() == 1 { self.parts[0].0 } else { "complex" }
    }
    fn part(&self, n: &str) -> Option<&[P<'a>]> {
        self.parts.iter().find(|p| p.0 == n).map(|p| p.1.as_slice())
    }
    fn has(&self, n: &str) -> bool {
        self.parts.iter().any(|p| p.0 == n)
    }
    /// The type names, for messages.
    fn show(&self) -> String {
        self.parts.iter().map(|p| p.0).collect::<Vec<_>>().join(" + ")
    }
}

struct Parser<'a> {
    s: &'a str,
    b: &'a [u8],
    i: usize,
    /// How many lists it is inside.
    deep: usize,
}

/// Lists inside lists, at most: a real file has about four.
const DEEPEST: usize = 64;

impl<'a> Parser<'a> {
    fn ws(&mut self) {
        loop {
            while self.i < self.b.len() && self.b[self.i].is_ascii_whitespace() {
                self.i += 1;
            }
            if self.b[self.i..].starts_with(b"/*") {
                match self.s[self.i + 2..].find("*/") {
                    Some(k) => self.i += k + 4,
                    None => self.i = self.b.len(),
                }
                continue;
            }
            break;
        }
    }
    fn peek(&mut self) -> u8 {
        self.ws();
        self.b.get(self.i).copied().unwrap_or(0)
    }
    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == c {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected `{}` at byte {} of the file", c as char, self.i))
        }
    }
    fn keyword(&mut self) -> &'a str {
        self.ws();
        let st = self.i;
        while self.i < self.b.len() && (self.b[self.i].is_ascii_alphanumeric() || self.b[self.i] == b'_' || self.b[self.i] == b'!') {
            self.i += 1;
        }
        &self.s[st..self.i]
    }
    fn args(&mut self) -> Result<Vec<P<'a>>, String> {
        self.expect(b'(')?;
        let mut out = Vec::new();
        if self.peek() == b')' {
            self.i += 1;
            return Ok(out);
        }
        self.deep += 1;
        if self.deep > DEEPEST {
            return Err(format!("lists more than {DEEPEST} deep at byte {} of the file", self.i));
        }
        loop {
            out.push(self.value()?);
            match self.peek() {
                b',' => self.i += 1,
                b')' => {
                    self.i += 1;
                    self.deep -= 1;
                    return Ok(out);
                }
                c => return Err(format!("unexpected `{}` at byte {} of the file", c as char, self.i)),
            }
        }
    }
    fn value(&mut self) -> Result<P<'a>, String> {
        match self.peek() {
            b'#' => {
                self.i += 1;
                let st = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                self.s[st..self.i].parse().map(P::Ref).map_err(|_| format!("bad reference at byte {st}"))
            }
            b'\'' => {
                self.i += 1;
                let st = self.i;
                loop {
                    match self.b.get(self.i) {
                        None => return Err("a string in the file is not closed".into()),
                        Some(b'\'') if self.b.get(self.i + 1) == Some(&b'\'') => self.i += 2,
                        Some(b'\'') => break,
                        _ => self.i += 1,
                    }
                }
                self.i += 1;
                Ok(P::Str(&self.s[st..self.i - 1]))
            }
            b'"' => {
                self.i += 1;
                while self.i < self.b.len() && self.b[self.i] != b'"' {
                    self.i += 1;
                }
                if self.i == self.b.len() {
                    return Err("the file ends inside a value".into());
                }
                self.i += 1;
                Ok(P::Null)
            }
            b'.' if self.b.get(self.i + 1).is_some_and(|c| c.is_ascii_alphabetic()) => {
                self.i += 1;
                let st = self.i;
                while self.i < self.b.len() && self.b[self.i] != b'.' {
                    self.i += 1;
                }
                if self.i == self.b.len() {
                    return Err("the file ends inside a value".into());
                }
                self.i += 1;
                Ok(P::Enum(&self.s[st..self.i - 1]))
            }
            b'$' | b'*' => {
                self.i += 1;
                Ok(P::Null)
            }
            b'(' => Ok(P::List(self.args()?)),
            c if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.' => {
                let st = self.i;
                self.i += 1;
                while self.i < self.b.len() && (self.b[self.i].is_ascii_digit() || matches!(self.b[self.i], b'.' | b'E' | b'e' | b'-' | b'+')) {
                    self.i += 1;
                }
                self.s[st..self.i].parse().map(P::Num).map_err(|_| format!("bad number `{}`", &self.s[st..self.i]))
            }
            c if c.is_ascii_alphabetic() => {
                let k = self.keyword();
                Ok(P::Typed(k, self.args()?))
            }
            c => Err(format!("unexpected `{}` at byte {} of the file", c as char, self.i)),
        }
    }
}

/// The DATA section's instances by number.
fn parse(s: &str) -> Result<HashMap<u32, Ent<'_>>, String> {
    let head = s.trim_start_matches('\u{feff}').trim_start();
    if !head.starts_with("ISO-10303-21") {
        return Err("this is not a STEP file (it does not start with ISO-10303-21)".into());
    }
    let mut p = Parser { s, b: s.as_bytes(), i: 0, deep: 0 };
    let mut out = HashMap::new();
    let mut from = 0;
    while let Some(k) = s[from..].find("DATA") {
        let at = from + k;
        from = at + 4;
        // The keyword `DATA` (with optional parameters) followed by `;`.
        let before_ok = at == 0 || !s.as_bytes()[at - 1].is_ascii_alphanumeric() && s.as_bytes()[at - 1] != b'_';
        p.i = at + 4;
        if !before_ok || !matches!(p.peek(), b';' | b'(') {
            continue;
        }
        if p.peek() == b'(' {
            p.args()?;
        }
        p.expect(b';')?;
        loop {
            match p.peek() {
                b'#' => {
                    p.i += 1;
                    let st = p.i;
                    while p.i < p.b.len() && p.b[p.i].is_ascii_digit() {
                        p.i += 1;
                    }
                    let id: u32 = s[st..p.i].parse().map_err(|_| format!("bad instance number at byte {st}"))?;
                    p.expect(b'=')?;
                    let mut parts = Vec::new();
                    if p.peek() == b'(' {
                        p.i += 1;
                        while p.peek() != b')' {
                            let k = p.keyword();
                            if k.is_empty() {
                                return Err(format!("bad complex instance #{id}"));
                            }
                            parts.push((k, p.args()?));
                        }
                        p.i += 1;
                    } else {
                        let k = p.keyword();
                        parts.push((k, p.args()?));
                    }
                    p.expect(b';')?;
                    out.insert(id, Ent { parts });
                }
                _ => break,
            }
        }
        from = p.i;
    }
    if out.is_empty() {
        return Err("the STEP file has no DATA section with instances".into());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------
// What came in

/// A STEP file read into one body.
#[derive(Debug)]
pub struct Imported {
    pub body: Body,
    /// Solids read (one per closed outer shell), and how many placed copies.
    pub solids: usize,
    /// The products' names, for the digest.
    pub names: Vec<String>,
    /// What was mended on the way in, one line per kind of repair (empty when nothing was).
    pub healed: Vec<String>,
    /// Each solid's colour (red, green, blue in 0..1) when the file gives one.
    pub colours: Vec<Option<[f64; 3]>>,
    /// Each solid by itself, where the assembly puts it, in the order of `body` (whose faces
    /// are numbered through all of them; these are each numbered from 1).
    pub parts: Vec<ImportedSolid>,
    /// Solids of the file that could not be read, when others could.
    pub skipped: Vec<Skipped>,
}

/// A solid that was left out of what came in.
#[derive(Clone, Debug)]
pub struct Skipped {
    /// Its number in the file, among all of its solids.
    pub number: usize,
    pub name: String,
    pub why: KernelError,
}

/// One solid of a CAD file: a part, or one placed copy of a part used several times.
#[derive(Clone, Debug, Default)]
pub struct ImportedSolid {
    /// Its number in the file from 1, those that could not be read counted too: it stays what it
    /// is when a later version reads more of them.
    pub number: usize,
    /// Copies of one shape have the same number here.
    pub shape: usize,
    /// The assemblies it is in, the outermost first.
    pub within: Vec<String>,
    /// What the file says it is made of, in its own words.
    pub material: Option<String>,
    /// g/cm3, when the file gives it.
    pub density: Option<f64>,
    /// What the file calls it: its product's name, or its own when the product has several
    /// solids and names them. Empty when the file does not say. Copies have the same name.
    pub name: String,
    pub body: Body,
    pub colour: Option<[f64; 3]>,
    /// What was mended in it, one line per kind of repair (on the first of several copies).
    pub healed: Vec<String>,
}

fn solid_kind(n: &str) -> bool {
    matches!(n, "MANIFOLD_SOLID_BREP" | "BREP_WITH_VOIDS" | "FACETED_BREP" | "SHELL_BASED_SURFACE_MODEL")
}

/// Read a STEP file's solids into one body, in millimetres, each where the file's
/// assembly placements put it.
pub fn read_step(text: &str) -> Result<Imported, KernelError> {
    read_step_inner(text).map_err(|e| e.within(crate::FaultOp::Import))
}

fn read_step_inner(text: &str) -> Result<Imported, KernelError> {
    crate::budget::guard("reading a STEP file")?;
    let ents = parse(text).map_err(|m| KernelError::new(format!("cannot read the STEP file: {m}")).at_stage(crate::FaultOp::Import, crate::Stage::Read, crate::FaultKind::Unreadable))?;
    let mut r = Reader::new(&ents);
    // A malformed file (a missing argument, a list where a number goes) must not bring the
    // build down.
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.read())) {
        Ok(x) => x,
        Err(_) => Err(KernelError::new("cannot read the STEP file: an instance in it is malformed (wrong number or kind of arguments)").at_stage(crate::FaultOp::Import, crate::Stage::Read, crate::FaultKind::Unreadable)),
    }
}

/// Maximum recursion depth when following STEP entity wrapper chains (prevents stack overflow on cyclic files).
const MAX_DEPTH: u32 = 32;

/// Decode ISO 10303-21 Part 21 string escapes (`''`, `\X\<hex>`, `\X2\<utf16be>\X0\`, `\S\<c>`).
fn decode_step_str(raw: &str) -> String {
    // (Writers break long lines inside a string too: the break is not part of it.)
    let joined: String;
    let raw = if raw.contains(['\n', '\r']) {
        joined = raw.replace(['\n', '\r'], "");
        joined.as_str()
    } else {
        raw
    };
    if !raw.contains('\\') && !raw.contains("''") {
        return raw.to_string();
    }
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0;
    let hex_byte = |a: u8, b: u8| -> Option<u8> {
        let d = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'A'..=b'F' => Some(c - b'A' + 10),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        };
        Some((d(a)? << 4) | d(b)?)
    };
    while i < bytes.len() {
        if bytes[i] == b'\'' && bytes.get(i + 1) == Some(&b'\'') {
            out.push('\'');
            i += 2;
        } else if bytes[i] == b'\\' && raw[i..].starts_with("\\X2\\") {
            let start = i + 4;
            if let Some(rel_end) = raw[start..].find("\\X0\\") {
                let hex = &bytes[start..start + rel_end];
                let mut units = Vec::with_capacity(hex.len() / 4);
                let mut j = 0;
                while j + 3 < hex.len() {
                    if let (Some(hi), Some(lo)) = (hex_byte(hex[j], hex[j + 1]), hex_byte(hex[j + 2], hex[j + 3])) {
                        units.push(u16::from_be_bytes([hi, lo]));
                    }
                    j += 4;
                }
                out.push_str(&String::from_utf16_lossy(&units));
                i = start + rel_end + 4;
            } else {
                out.push('\\');
                i += 1;
            }
        } else if bytes[i] == b'\\' && raw[i..].starts_with("\\X\\") && i + 4 < bytes.len() {
            if let Some(v) = hex_byte(bytes[i + 3], bytes[i + 4]) {
                out.push(v as char);
                i += 5;
            } else {
                out.push('\\');
                i += 1;
            }
        } else if bytes[i] == b'\\' && raw[i..].starts_with("\\S\\") && i + 3 < bytes.len() {
            // (A letter past ASCII there is not what the standard means: kept as it is.)
            let c = raw[i + 3..].chars().next().unwrap();
            out.push(if c.is_ascii() { (c as u8 + 128) as char } else { c });
            i += 3 + c.len_utf8();
        } else {
            let ch = raw[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    out
}

struct Reader<'a, 'b> {
    e: &'b HashMap<u32, Ent<'a>>,
    /// Millimetres per length unit, radians per angle unit, of the representation being read.
    len: f64,
    ang: f64,
    /// Declared length uncertainty (mm) of the representation being read, if given.
    unc: f64,
    cache_s: HashMap<u32, Surface>,
    /// What was mended on the way in.
    heals: RefCell<Heals>,
    /// The cuts each edge of a spherical face over a pole gets, where the face is split
    /// (found on a first try at its solid).
    cuts: HashMap<u32, Vec<Cut>>,
    /// Split plans by face.
    plans: HashMap<u32, Plan>,
    /// Vertices of the file that are one vertex written twice (a gap in a face's boundary),
    /// and edges written twice, once for each face: (the edge used, the same way round).
    valias: HashMap<u32, u32>,
    ealias: HashMap<u32, (u32, bool)>,
    /// Faces round a cylinder, cone, sphere, torus or periodic spline with no seam edge: the
    /// half-plane through the axis a seam is added along.
    seams: HashMap<u32, Cut>,
    /// Periodic B-spline seam metadata by face id: (along_u, cut_param, surface).
    spline_seams: HashMap<u32, (bool, f64, Arc<SplineSurface>)>,
    /// Torus meridian-wrapping seam metadata by face id: cut angle `v` (constant latitude circle).
    torus_v_seams: HashMap<u32, f64>,
    /// Conical faces reaching the apex with a wrapping base loop and no seam edge: index of
    /// the wrapping loop (cut to connect to the cone apex).
    cone_apex_seams: HashMap<u32, usize>,
    /// Cylinder faces whose wrapping loops cannot be cut by one full meridian (e.g. helical
    /// threads): axial bridge `(w0, w1, v0_step, v1_step_opt)`. When `v1_step_opt` is `None`,
    /// slot 1 comes from `b.split_verts[&(fid, 1)]` (vertex-to-curve cut).
    bridge_seams: HashMap<u32, (usize, usize, u32, Option<u32>)>,
    /// Spherical faces set up about another axis than the file's (a band round the ball).
    turns: HashMap<u32, Vec3>,
    /// Spherical faces of the solid being read whose boundary winds round the rest of the
    /// ball: they go over both poles, or their orientation flag is wrong.
    big_spheres: std::collections::BTreeSet<u32>,
    /// Edges of the solid being read that more than two faces use: surfaces touch along them.
    touching: std::collections::BTreeSet<u32>,
}

/// A half-plane through a surface's axis that a seamless round face is cut along.
#[derive(Clone, Copy, Debug)]
struct Cut {
    face: u32,
    k: usize,
    o: Vec3,
    dir: Vec3,
    n: Vec3,
    /// Indices of the two loops wrapping the axis (the rest are interior holes).
    wrap: [usize; 2],
}

/// How a spherical face over a pole is split: about the axis through `c` (a unit direction
/// from the centre `o`), along half-planes in the directions `dirs`.
#[derive(Clone, Debug)]
struct Plan {
    o: Vec3,
    r: f64,
    c: Vec3,
    dirs: Vec<Vec3>,
}

impl<'a, 'b> Reader<'a, 'b> {
    fn new(e: &'b HashMap<u32, Ent<'a>>) -> Self {
        Reader { e, len: 1.0, ang: 1.0, unc: 0.0, cache_s: HashMap::new(), heals: RefCell::new(Heals::default()), cuts: HashMap::new(), plans: HashMap::new(), valias: HashMap::new(), ealias: HashMap::new(), seams: HashMap::new(), spline_seams: HashMap::new(), torus_v_seams: HashMap::new(), cone_apex_seams: HashMap::new(), bridge_seams: HashMap::new(), turns: HashMap::new(), big_spheres: Default::default(), touching: Default::default() }
    }
    fn heal(&self, k: Kind, id: u32, v: f64) {
        self.heals.borrow_mut().add(k, id, v);
    }
}

type R<T> = Result<T, KernelError>;

fn err<T>(m: impl Into<String>) -> R<T> {
    Err(KernelError::new(m))
}

/// An entity the reader does not take yet.
fn unsupported<T>(m: impl Into<String>) -> R<T> {
    Err(KernelError::new(m).kind(crate::FaultKind::Unsupported))
}

/// A rigid move: points in `inner` taken to `outer` (as a frame: `to_world` applies it).
fn compose(outer: &Frame, inner: &Frame) -> Frame {
    outer.compose(inner)
}

fn inverse(f: &Frame) -> Frame {
    let o = v3(-f.origin.dot(f.x), -f.origin.dot(f.y), -f.origin.dot(f.z));
    Frame { origin: o, x: v3(f.x.x, f.y.x, f.z.x), y: v3(f.x.y, f.y.y, f.z.y), z: v3(f.x.z, f.y.z, f.z.z) }
}

impl<'a, 'b> Reader<'a, 'b> {
    fn get(&self, id: u32) -> R<&'b Ent<'a>> {
        self.e.get(&id).ok_or_else(|| KernelError::new(format!("the STEP file refers to #{id}, which it does not define")))
    }
    fn refp(p: &P) -> R<u32> {
        match p {
            P::Ref(r) => Ok(*r),
            _ => err("the STEP file has a value where a reference was expected"),
        }
    }
    fn num(p: &P) -> R<f64> {
        match p {
            P::Num(x) => Ok(*x),
            P::Typed(_, a) if a.len() == 1 => Self::num(&a[0]),
            _ => err("the STEP file has a value where a number was expected"),
        }
    }
    fn list<'p>(p: &'p P<'a>) -> R<&'p [P<'a>]> {
        match p {
            P::List(x) => Ok(x),
            _ => err("the STEP file has a value where a list was expected"),
        }
    }
    fn logical(p: &P) -> bool {
        !matches!(p, P::Enum(e) if e.eq_ignore_ascii_case("F"))
    }
    /// Arguments of a simple instance of one of `names` (or that part of a complex one).
    fn args(&self, id: u32, names: &[&str]) -> R<(&'a str, &'b [P<'a>])> {
        let e = self.get(id)?;
        for (pn, a) in &e.parts {
            if names.contains(pn) {
                return Ok((*pn, a.as_slice()));
            }
        }
        err(format!("#{id} is a {}, where the STEP reader expected {}", e.show(), names.join(" or ")))
    }

    fn unsupported<T>(&self, id: u32, what: &str) -> R<T> {
        let e = self.get(id)?;
        Err(KernelError::new(format!("the STEP file uses {} (#{id}) for {what}, which Ploceus cannot read yet", e.show())).kind(crate::FaultKind::Unsupported)
            .hint("export the part again from its CAD program with analytic and B-spline surfaces only (no offset or trimmed surfaces), or leave it out"))
    }

    // ---- units ----

    /// Set the length, angle and uncertainty units from a representation context.
    fn units(&mut self, ctx: u32) {
        let (old_len, old_ang) = (self.len, self.ang);
        self.len = 1.0;
        self.ang = 1.0;
        self.unc = 0.0;
        let Ok(e) = self.get(ctx) else { return };
        if let Some(a) = e.part("GLOBAL_UNIT_ASSIGNED_CONTEXT")
            && let Some(P::List(us)) = a.first()
        {
            for u in us {
                let Ok(id) = Self::refp(u) else { continue };
                if let Some((kind, f)) = self.unit(id, 0) {
                    match kind {
                        "LENGTH" => self.len = f,
                        "ANGLE" => self.ang = f,
                        _ => {}
                    }
                }
            }
        }
        if let Some(a) = e.part("GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT")
            && let Some(P::List(us)) = a.first()
        {
            for u in us {
                let Ok(id) = Self::refp(u) else { continue };
                let Ok(ue) = self.get(id) else { continue };
                if let Some(m) = ue.part("UNCERTAINTY_MEASURE_WITH_UNIT")
                    && m.len() >= 2
                    && let Ok(val) = Self::num(&m[0])
                    && let Ok(uid) = Self::refp(&m[1])
                    && let Some(("LENGTH", f)) = self.unit(uid, 0)
                {
                    let mm = (val * f).abs();
                    if mm.is_finite() && mm > self.unc {
                        self.unc = mm;
                    }
                }
            }
        }
        if self.len != old_len || self.ang != old_ang {
            self.cache_s.clear();
        }
    }

    /// Maximum gap (mm) accepted when mending vertex/edge/face mismatches for the current context.
    fn max_gap(&self) -> f64 {
        MAX_GAP.max(self.unc.min(0.2))
    }

    /// `max_gap` for one edge, more where the edge is long.
    fn max_edge_gap(&self, c: &Curve, t0: f64, t1: f64) -> f64 {
        let at = |k: usize| c.eval(t0 + (t1 - t0) * k as f64 / 16.0);
        let len: f64 = (0..16).map(|k| at(k).distance(at(k + 1))).sum();
        self.max_gap().max(LONG_GAP.min(LONG_GAP_PART * len))
    }

    /// Maximum curve-to-surface deviation (mm) accepted in `chain()` for the current context.
    fn max_face_dev(&self) -> f64 {
        LONG_GAP.max(self.unc.min(0.2))
    }

    /// A unit's kind and size (mm or rad).
    fn unit(&self, id: u32, depth: u32) -> Option<(&'static str, f64)> {
        let e = self.get(id).ok()?;
        let kind = if e.has("LENGTH_UNIT") {
            "LENGTH"
        } else if e.has("PLANE_ANGLE_UNIT") {
            "ANGLE"
        } else {
            return None;
        };
        if let Some(a) = e.part("SI_UNIT") {
            let prefix = match a.first() {
                Some(P::Enum(p)) => match p.to_ascii_uppercase().as_str() {
                    "MILLI" => 1e-3,
                    "CENTI" => 1e-2,
                    "DECI" => 1e-1,
                    "KILO" => 1e3,
                    "MICRO" => 1e-6,
                    "NANO" => 1e-9,
                    _ => 1.0,
                },
                _ => 1.0,
            };
            return Some((kind, if kind == "LENGTH" { prefix * 1000.0 } else { prefix }));
        }
        if let Some(a) = e.part("CONVERSION_BASED_UNIT") {
            if depth > 4 {
                return None;
            }
            // (name, LENGTH_MEASURE_WITH_UNIT(value, unit))
            let mwu = self.get(Self::refp(a.get(1)?).ok()?).ok()?;
            let m = mwu.parts[0].1.as_slice();
            let v = Self::num(m.first()?).ok()?;
            let (_, f) = self.unit(Self::refp(m.get(1)?).ok()?, depth + 1)?;
            return Some((kind, v * f));
        }
        None
    }

    // ---- geometry ----

    fn point(&self, id: u32) -> R<Vec3> {
        let (_, a) = self.args(id, &["CARTESIAN_POINT"])?;
        let c = Self::list(&a[1])?;
        let x = |k: usize| c.get(k).map_or(Ok(0.0), Self::num);
        Ok(v3(x(0)?, x(1)?, x(2)?) * self.len)
    }
    fn direction(&self, id: u32) -> R<Vec3> {
        let (_, a) = self.args(id, &["DIRECTION"])?;
        let c = Self::list(&a[1])?;
        let x = |k: usize| c.get(k).map_or(Ok(0.0), Self::num);
        v3(x(0)?, x(1)?, x(2)?).try_normalized().ok_or_else(|| KernelError::new(format!("direction #{id} has zero length")))
    }
    fn axis(&self, id: u32) -> R<Frame> {
        let (_, a) = self.args(id, &["AXIS2_PLACEMENT_3D"])?;
        let o = self.point(Self::refp(&a[1])?)?;
        let z = match a.get(2) {
            Some(P::Ref(r)) => self.direction(*r)?,
            _ => Vec3::Z,
        };
        let x = match a.get(3) {
            Some(P::Ref(r)) => self.direction(*r)?,
            _ => {
                if z.cross(Vec3::X).length() > 1e-6 {
                    Vec3::X
                } else {
                    Vec3::Z
                }
            }
        };
        Ok(Frame::new(o, z, x))
    }

    /// A B-spline curve's degree, knots, poles and weights (empty when polynomial).
    fn spline_parts(&self, id: u32) -> R<(usize, Vec<f64>, Vec<Vec3>, Vec<f64>)> {
        let e = self.get(id)?;
        let (deg, pts) = match (e.part("B_SPLINE_CURVE_WITH_KNOTS"), e.part("B_SPLINE_CURVE")) {
            (_, Some(a)) => (Self::num(&a[0])? as usize, &a[1]),
            (Some(a), None) => (Self::num(&a[1])? as usize, &a[2]),
            _ => unreachable!(),
        };
        let pts: Vec<Vec3> = Self::list(pts)?.iter().map(|p| self.point(Self::refp(p)?)).collect::<R<_>>()?;
        let ka = match (e.part("B_SPLINE_CURVE"), e.part("B_SPLINE_CURVE_WITH_KNOTS")) {
            (Some(_), Some(k)) => k,
            (None, Some(k)) => &k[6..],
            _ => return self.unsupported(id, "a curve"),
        };
        let knots = expand(Self::list(&ka[0])?, Self::list(&ka[1])?)?;
        let w = match e.part("RATIONAL_B_SPLINE_CURVE") {
            Some(a) => Self::list(&a[0])?.iter().map(Self::num).collect::<R<Vec<f64>>>()?,
            None => Vec::new(),
        };
        if deg < 1 || deg > MAX_READ_DEG {
            return unsupported(format!("B-spline curve #{id} is of degree {deg}; Ploceus reads degrees 1 to {MAX_READ_DEG}"));
        }
        if knots.len() != pts.len() + deg + 1 || (!w.is_empty() && w.len() != pts.len()) {
            return err(format!("B-spline curve #{id} has {} knots for {} poles of degree {deg}", knots.len(), pts.len()));
        }
        Ok((deg, knots, pts, w))
    }

    /// A curve above the degree Ploceus's splines carry, refitted at degree 5 within
    /// `FIT_TOL` (its ends kept exactly).
    fn lower_curve(&self, id: u32, deg: usize, k: Vec<f64>, c: Vec<Vec3>, w: Vec<f64>) -> R<(usize, Vec<f64>, Vec<Vec3>, Vec<f64>)> {
        if deg <= ploceus_geom::nurbs::MAX_DEG {
            return Ok((deg, k, c, w));
        }
        let rational = !w.is_empty();
        let h = step_fit::to_h(&c, &w);
        let Some((k2, cols, dev)) = step_fit::refit(deg, &k, &[h], step_fit::FIT_DEG, FIT_TOL) else {
            return unsupported(format!("B-spline curve #{id} is of degree {deg}, and no spline of degree {} up to Ploceus's limit follows it within {FIT_TOL:.0e} mm", step_fit::FIT_DEG))
                .map_err(|e: KernelError| e.hint("export the part again with splines of degree 7 or less (most CAD programs have a STEP option for it)"));
        };
        self.heal(Kind::Refit, id, dev);
        let (c2, w2) = step_fit::from_h(&cols[0], rational);
        Ok((step_fit::FIT_DEG, k2, c2, w2))
    }

    /// A surface above the degree Ploceus's splines carry in either direction, refitted at
    /// degree 5 there (each direction within half of `FIT_TOL`).
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn lower_surface(&self, id: u32, du: usize, dv: usize, ku: Vec<f64>, kv: Vec<f64>, nu: usize, nv: usize, ctrl: Vec<Vec3>, w: Vec<f64>) -> R<(usize, usize, Vec<f64>, Vec<f64>, usize, usize, Vec<Vec3>, Vec<f64>)> {
        let max = ploceus_geom::nurbs::MAX_DEG;
        if du <= max && dv <= max {
            return Ok((du, dv, ku, kv, nu, nv, ctrl, w));
        }
        let rational = !w.is_empty();
        // Homogeneous poles, row i (along u) by column j (along v).
        let mut h: Vec<Vec<step_fit::H>> = (0..nu).map(|i| step_fit::to_h(&ctrl[i * nv..(i + 1) * nv], if rational { &w[i * nv..(i + 1) * nv] } else { &[] })).collect();
        let (mut du2, mut dv2, mut ku2, mut kv2) = (du, dv, ku, kv);
        let mut worst: f64 = 0.0;
        let fail = || {
            KernelError::new(format!("B-spline surface #{id} is of degree {du} x {dv}, and no spline of degree {} up to Ploceus's limit follows it within {FIT_TOL:.0e} mm", step_fit::FIT_DEG)).kind(crate::FaultKind::Unsupported)
                .hint("export the part again with splines of degree 7 or less (most CAD programs have a STEP option for it)")
        };
        if du > max {
            // Along u: one curve per column j.
            let cols: Vec<Vec<step_fit::H>> = (0..h[0].len()).map(|j| h.iter().map(|r| r[j]).collect()).collect();
            let (k2, f, dev) = step_fit::refit(du, &ku2, &cols, step_fit::FIT_DEG, FIT_TOL / 2.0).ok_or_else(fail)?;
            let n2 = f[0].len();
            h = (0..n2).map(|i| f.iter().map(|c| c[i]).collect()).collect();
            ku2 = k2;
            du2 = step_fit::FIT_DEG;
            worst = worst.max(dev);
        }
        if dv > max {
            let (k2, f, dev) = step_fit::refit(dv, &kv2, &h, step_fit::FIT_DEG, FIT_TOL / 2.0).ok_or_else(fail)?;
            h = f;
            kv2 = k2;
            dv2 = step_fit::FIT_DEG;
            worst = worst.max(dev);
        }
        self.heal(Kind::Refit, id, worst);
        let (nu2, nv2) = (h.len(), h[0].len());
        let flat: Vec<step_fit::H> = h.concat();
        let (c2, w2) = step_fit::from_h(&flat, rational);
        Ok((du2, dv2, ku2, kv2, nu2, nv2, c2, w2))
    }

    fn curve(&self, id: u32) -> R<Curve> {
        self.curve_d(id, 0)
    }

    fn curve_d(&self, id: u32, depth: u32) -> R<Curve> {
        if depth > MAX_DEPTH {
            return err(format!("curve #{id} references itself in a cycle"));
        }
        let e = self.get(id)?;
        if e.has("B_SPLINE_CURVE_WITH_KNOTS") || e.has("B_SPLINE_CURVE") && e.has("RATIONAL_B_SPLINE_CURVE") {
            let (deg, k, c, w) = self.spline_parts(id)?;
            let (k, c, w) = clamp(deg, k, c, w);
            let (deg, k, c, w) = self.lower_curve(id, deg, k, c, w)?;
            return Ok(Curve::Spline(Arc::new(SplineCurve::new(deg, k, c, w, false, 0.0))));
        }
        let (n, a) = (e.name(), e.parts[0].1.as_slice());
        match n {
            "LINE" => {
                let p = self.point(Self::refp(&a[1])?)?;
                let (_, v) = self.args(Self::refp(&a[2])?, &["VECTOR"])?;
                let d = self.direction(Self::refp(&v[1])?)?;
                Ok(Curve::Line { origin: p, dir: d })
            }
            "CIRCLE" => Ok(Curve::Circle { frame: self.axis(Self::refp(&a[1])?)?, radius: Self::num(&a[2])? * self.len }),
            "ELLIPSE" => {
                let f = self.axis(Self::refp(&a[1])?)?;
                let (ra, rb) = (Self::num(&a[2])? * self.len, Self::num(&a[3])? * self.len);
                let (k, c, w) = arc_nurbs(&Frame::WORLD, 1.0, 0.0, TAU);
                let c: Vec<Vec3> = c.iter().map(|q| f.to_world(v3(q.x * ra, q.y * rb, 0.0))).collect();
                let k: Vec<f64> = k.iter().map(|x| x * TAU).collect();
                Ok(Curve::Spline(Arc::new(SplineCurve::new(2, k, c, w, true, 0.0))))
            }
            "POLYLINE" => {
                let pts: Vec<Vec3> = Self::list(&a[1])?.iter().map(|p| self.point(Self::refp(p)?)).collect::<R<_>>()?;
                if pts.len() < 2 {
                    return err(format!("polyline #{id} has fewer than two points"));
                }
                if pts.len() == 2 {
                    return Ok(Curve::line_through(pts[0], pts[1]));
                }
                let mut ts = vec![0.0];
                for w in pts.windows(2) {
                    ts.push(ts.last().unwrap() + w[0].distance(w[1]));
                }
                let k = clamped_knots(1, 0.0, *ts.last().unwrap(), &ts[1..ts.len() - 1]);
                Ok(Curve::Spline(Arc::new(SplineCurve::new(1, k, pts, Vec::new(), false, 0.0))))
            }
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "BOUNDED_SURFACE_CURVE" => self.curve_d(Self::refp(&a[1])?, depth + 1),
            "TRIMMED_CURVE" => self.curve_d(Self::refp(&a[1])?, depth + 1),
            "HYPERBOLA" | "PARABOLA" => self.unsupported(id, "an unbounded conic curve without endpoints"),
            "BEZIER_CURVE" | "UNIFORM_CURVE" | "QUASI_UNIFORM_CURVE" => {
                let deg = Self::num(&a[1])? as usize;
                let pts: Vec<Vec3> = Self::list(&a[2])?.iter().map(|p| self.point(Self::refp(p)?)).collect::<R<_>>()?;
                let n = pts.len();
                if deg < 1 || deg > MAX_READ_DEG || n <= deg {
                    return self.unsupported(id, "a curve");
                }
                let k: Vec<f64> = match e.name() {
                    "BEZIER_CURVE" => clamped_knots(deg, 0.0, 1.0, &[]),
                    "UNIFORM_CURVE" => (0..n + deg + 1).map(|i| i as f64).collect(),
                    _ => clamped_knots(deg, 0.0, (n - deg) as f64, &(1..n - deg).map(|i| i as f64).collect::<Vec<_>>()),
                };
                let (k, c, w) = clamp(deg, k, pts, Vec::new());
                let (deg, k, c, w) = self.lower_curve(id, deg, k, c, w)?;
                Ok(Curve::Spline(Arc::new(SplineCurve::new(deg, k, c, w, false, 0.0))))
            }
            _ => self.unsupported(id, "an edge's curve"),
        }
    }

    /// A curve as NURBS pieces (degree, knots, poles, weights) over the range a face needs.
    fn curve_nurbs(&self, id: u32, near: &[Vec3]) -> R<(usize, Vec<f64>, Vec<Vec3>, Vec<f64>)> {
        let c = self.curve(id)?;
        Ok(match c {
            Curve::Spline(s) => (s.degree, s.knots.clone(), s.ctrl.clone(), s.weights.clone()),
            Curve::Circle { frame, radius } => {
                let (k, c, w) = arc_nurbs(&frame, radius, 0.0, TAU);
                (2, k, c, w)
            }
            Curve::Line { origin, dir } => {
                let ts: Vec<f64> = near.iter().map(|p| (*p - origin).dot(dir)).collect();
                let (lo, hi) = ts.iter().fold((0.0f64, 1.0f64), |(a, b), t| (a.min(*t), b.max(*t)));
                let m = 0.1 * (hi - lo) + 1.0;
                (1, vec![0.0, 0.0, 1.0, 1.0], vec![origin + dir * (lo - m), origin + dir * (hi + m)], Vec::new())
            }
            Curve::Section(_) => return self.unsupported(id, "a swept curve"),
        })
    }

    /// The surface of a face; `near` are points of the face (its edges), for unbounded
    /// directions that become a finite NURBS.
    fn surface(&mut self, id: u32, near: &[Vec3]) -> R<Surface> {
        if let Some(s) = self.cache_s.get(&id) {
            return Ok(s.clone());
        }
        let s = self.surface_new(id, near)?;
        if !self.sized_by_face(id, 0) {
            self.cache_s.insert(id, s.clone());
        }
        Ok(s)
    }

    /// Does the surface's extent come from the face it bounds (an extrusion along a vector,
    /// or a surface built on one)? Then it is not shared between faces.
    fn sized_by_face(&self, id: u32, depth: u32) -> bool {
        let Ok(e) = self.get(id) else { return false };
        match e.name() {
            "SURFACE_OF_LINEAR_EXTRUSION" => true,
            "OFFSET_SURFACE" | "RECTANGULAR_TRIMMED_SURFACE" if depth < 8 => e.parts[0].1.get(1).and_then(|p| Self::refp(p).ok()).is_some_and(|b| self.sized_by_face(b, depth + 1)),
            _ => false,
        }
    }

    fn surface_new(&self, id: u32, near: &[Vec3]) -> R<Surface> {
        self.surface_new_d(id, near, 0)
    }

    fn surface_new_d(&self, id: u32, near: &[Vec3], depth: u32) -> R<Surface> {
        if depth > MAX_DEPTH {
            return err(format!("surface #{id} references itself in a cycle"));
        }
        let e = self.get(id)?;
        if e.has("B_SPLINE_SURFACE_WITH_KNOTS") || e.has("B_SPLINE_SURFACE") && e.has("RATIONAL_B_SPLINE_SURFACE") {
            return self.spline_surface(id);
        }
        let (n, a) = (e.name(), e.parts[0].1.as_slice());
        let f = || self.axis(Self::refp(&a[1])?);
        match n {
            "PLANE" => Ok(Surface::Plane { frame: f()? }),
            "CYLINDRICAL_SURFACE" => Ok(Surface::Cylinder { frame: f()?, radius: Self::num(&a[2])? * self.len }),
            "CONICAL_SURFACE" => {
                let (r, ang) = (Self::num(&a[2])? * self.len, Self::num(&a[3])? * self.ang);
                if ang.abs() < 1e-12 {
                    return Ok(Surface::Cylinder { frame: f()?, radius: r });
                }
                Ok(Surface::Cone { frame: f()?, radius: r, half_angle: ang })
            }
            "SPHERICAL_SURFACE" => Ok(Surface::Sphere { frame: f()?, radius: Self::num(&a[2])? * self.len }),
            "TOROIDAL_SURFACE" | "DEGENERATE_TOROIDAL_SURFACE" => Ok(Surface::Torus { frame: f()?, major: Self::num(&a[2])? * self.len, minor: Self::num(&a[3])? * self.len }),
            "SURFACE_OF_LINEAR_EXTRUSION" => {
                let cid = Self::refp(&a[1])?;
                let (_, v) = self.args(Self::refp(&a[2])?, &["VECTOR"])?;
                let d = self.direction(Self::refp(&v[1])?)?;
                // Exact analytic recognition for lines -> Plane and circles -> Cylinder.
                if let Ok(c) = self.curve(cid) {
                    match c {
                        Curve::Line { origin, dir } => {
                            if let Some(n) = dir.cross(d).try_normalized() {
                                return Ok(Surface::Plane { frame: Frame::new(origin, n, dir) });
                            }
                        }
                        Curve::Circle { frame, radius } if frame.z.cross(d).length() < 1e-9 => {
                            return Ok(Surface::Cylinder { frame, radius });
                        }
                        _ => {}
                    }
                }
                // The curve swept along the vector: degree 1 across, over the face's reach.
                let (du, ku, cu, wu) = self.curve_nurbs(cid, near)?;
                let base = cu.first().copied().unwrap_or(Vec3::ZERO);
                let span = |ps: &[Vec3]| ps.iter().map(|p| (*p - base).dot(d)).fold((0.0f64, 0.0f64), |(a, b), t| (a.min(t), b.max(t)));
                let ((plo, phi), (clo, chi)) = (span(near), span(&cu));
                // (A curve that itself runs along the vector: how far a point is swept is
                // measured from the curve's own point under it, not from where it starts.)
                let (lo, hi) = (plo - chi, phi - clo);
                let m = 0.1 * (hi - lo) + 1.0;
                let (lo, hi) = (lo - m, hi + m);
                let mut ctrl = Vec::with_capacity(2 * cu.len());
                let mut w = Vec::new();
                for (i, p) in cu.iter().enumerate() {
                    ctrl.push(*p + d * lo);
                    ctrl.push(*p + d * hi);
                    if !wu.is_empty() {
                        w.push(wu[i]);
                        w.push(wu[i]);
                    }
                }
                let nu = cu.len();
                let closed_u = nu > du + 1
                    && cu[0].distance(cu[nu - 1]) < 1e-7
                    && (wu.is_empty() || (wu[0] - wu[nu - 1]).abs() < 1e-12);
                let ku = if closed_u {
                    let (a, b) = (ku[du], ku[nu]);
                    ku.iter().map(|x| (x - a) / (b - a) * TAU).collect::<Vec<f64>>()
                } else {
                    ku
                };
                Ok(Surface::Spline(Arc::new(SplineSurface::new(du, 1, ku, vec![lo, lo, hi, hi], nu, 2, ctrl, w, closed_u, false, 0.0))))
            }
            "SURFACE_OF_REVOLUTION" => {
                let cid = Self::refp(&a[1])?;
                let (_, ax) = self.args(Self::refp(&a[2])?, &["AXIS1_PLACEMENT"])?;
                let o = self.point(Self::refp(&ax[1])?)?;
                let z = match ax.get(2) {
                    Some(P::Ref(r)) => self.direction(*r)?,
                    _ => Vec3::Z,
                };
                // Exact analytic recognition for revolved lines/circles (avoids singular
                // pinched splines at the axis, e.g. revolved flat discs).
                if let Ok(c) = self.curve(cid) {
                    match c {
                        Curve::Line { origin, dir } => {
                            let dz = dir.dot(z);
                            let rel = origin - o;
                            let h0 = rel.dot(z);
                            let rad_v = rel - z * h0;
                            if dz.abs() < 1e-9 {
                                let po = o + z * h0;
                                let x = rad_v.try_normalized().unwrap_or_else(|| z.any_perpendicular());
                                return Ok(Surface::Plane { frame: Frame::new(po, z, x) });
                            }
                            let perp = dir - z * dz;
                            if perp.length() < 1e-9 {
                                let r = rad_v.length();
                                if r > 1e-9 {
                                    return Ok(Surface::Cylinder { frame: Frame::new(o, z, rad_v / r), radius: r });
                                }
                            } else if rel.dot(dir.cross(z)).abs() < 1e-9 {
                                // Coplanar slanted line: exact cone.
                                let r_p = rad_v.length();
                                let radial = if r_p > 1e-9 { rad_v / r_p } else { (perp / perp.length()).normalized() };
                                let slope = perp.dot(radial) / dz;
                                let r0 = r_p - h0 * slope;
                                let ha = slope.datan();
                                // Keep frame origin on the positive side of the apex when r0 is tiny/negative.
                                let (fr_o, r_pos) = if r0 > 1e-6 {
                                    (o, r0)
                                } else {
                                    let shift = (1.0 - r0) / slope;
                                    (o + z * shift, 1.0)
                                };
                                if ha.abs() < 1e-12 {
                                    return Ok(Surface::Cylinder { frame: Frame::new(o, z, radial), radius: r_p });
                                }
                                return Ok(Surface::Cone { frame: Frame::new(fr_o, z, radial), radius: r_pos, half_angle: ha });
                            }
                        }
                        Curve::Circle { frame: cf, radius } => {
                            let rel = cf.origin - o;
                            // Meridian plane contains the axis (circle normal perpendicular to axis and passing through it).
                            if cf.z.dot(z).abs() < 1e-9 && rel.dot(cf.z).abs() < 1e-9 {
                                let h = rel.dot(z);
                                let rad_v = rel - z * h;
                                let major = rad_v.length();
                                let co = o + z * h;
                                if major < 1e-9 {
                                    return Ok(Surface::Sphere { frame: Frame::new(co, z, z.any_perpendicular()), radius });
                                }
                                return Ok(Surface::Torus { frame: Frame::new(co, z, rad_v / major), major, minor: radius });
                            }
                        }
                        _ => {}
                    }
                }
                // A full turn of the profile about the axis: u round it (a rational circle),
                // v along the profile.
                let (dv, kv, cv, wv) = self.curve_nurbs(cid, near)?;
                let x = (cv.iter().map(|p| *p - o - z * (*p - o).dot(z)).fold(Vec3::ZERO, |a, b| if b.length() > a.length() { b } else { a })).try_normalized().unwrap_or_else(|| z.any_perpendicular());
                let fr = Frame::new(o, z, x);
                let (ku, cu, wu) = arc_nurbs(&Frame::WORLD, 1.0, 0.0, TAU);
                let ku: Vec<f64> = ku.iter().map(|k| k * TAU).collect();
                let (nu, nv) = (cu.len(), cv.len());
                let mut ctrl = Vec::with_capacity(nu * nv);
                let mut w = Vec::with_capacity(nu * nv);
                for i in 0..nu {
                    for j in 0..nv {
                        let l = fr.to_local(cv[j]);
                        let r = (l.x * l.x + l.y * l.y).sqrt();
                        let a0 = l.y.datan2(l.x);
                        let (s, c) = a0.dsin_cos();
                        // The pole of the unit circle turned to the profile point's angle,
                        // scaled by its radius.
                        let q = cu[i];
                        let (qx, qy) = (q.x * c - q.y * s, q.x * s + q.y * c);
                        ctrl.push(fr.to_world(v3(qx * r, qy * r, l.z)));
                        w.push(wu[i] * if wv.is_empty() { 1.0 } else { wv[j] });
                    }
                }
                Ok(Surface::Spline(Arc::new(SplineSurface::new(2, dv, ku, kv, nu, nv, ctrl, w, true, false, 0.0))))
            }
            "RECTANGULAR_TRIMMED_SURFACE" => self.surface_new_d(Self::refp(&a[1])?, near, depth + 1),
            "OFFSET_SURFACE" => {
                // (name, basis, distance, self_intersect): the basis moved along its own
                // normal. Exact for planes, cylinders, cones, spheres and tori; a B-spline
                // basis gets a B-spline within the offset tolerance.
                let base_id = Self::refp(&a[1])?;
                let base = self.surface_new_d(base_id, near, depth + 1)?;
                let d = Self::num(&a[2])? * self.len * if self.looks_back(base_id, 0) { -1.0 } else { 1.0 };
                let s = crate::offset::offset_surface(&base, d).map_err(|e| {
                    let m = format!("offset surface #{id} ({d:.3} mm from #{base_id}) cannot be made: {}", e.message);
                    KernelError { hint: None, ..e.reworded(m).within(crate::FaultOp::Import) }
                        .stage(crate::Stage::Read)
                        .hint("export the part again with offset faces converted to B-splines (or as a plain solid), or leave it out")
                })?;
                if matches!(base, Surface::Spline(_)) {
                    self.heal(Kind::OffsetFit, id, crate::offset::OFFSET_TOL);
                } else {
                    self.heal(Kind::OffsetExact, id, 0.0);
                }
                Ok(s)
            }
            "BEZIER_SURFACE" | "UNIFORM_SURFACE" | "QUASI_UNIFORM_SURFACE" => self.special_spline_surface(id),
            _ => self.unsupported(id, "a face's surface"),
        }
    }

    /// Does a swept surface that is read as the plane, cylinder, cone, ball or ring it is look
    /// the other way than that does? (Its own way out is the sweep's: an arc drawn downwards
    /// and turned about an axis makes a ball that looks inwards.)
    fn looks_back(&self, id: u32, depth: u32) -> bool {
        let Ok(e) = self.get(id) else { return false };
        let a = e.parts[0].1.as_slice();
        let to = |k: usize| a.get(k).and_then(|p| Self::refp(p).ok());
        match e.name() {
            "OFFSET_SURFACE" | "RECTANGULAR_TRIMMED_SURFACE" if depth < MAX_DEPTH => to(1).is_some_and(|b| self.looks_back(b, depth + 1)),
            n @ ("SURFACE_OF_LINEAR_EXTRUSION" | "SURFACE_OF_REVOLUTION") => {
                let made = || -> Option<bool> {
                    let c = self.curve(to(1)?).ok()?;
                    if !matches!(c, Curve::Line { .. } | Curve::Circle { .. }) {
                        return None;
                    }
                    let s = self.surface_new(id, &[]).ok()?;
                    // Where the sweep and the curve run along it, and which way is out of it.
                    let sweep: Box<dyn Fn(Vec3) -> Vec3> = if n == "SURFACE_OF_REVOLUTION" {
                        let (_, ax) = self.args(to(2)?, &["AXIS1_PLACEMENT"]).ok()?;
                        let o = self.point(Self::refp(ax.get(1)?).ok()?).ok()?;
                        let z = if let Some(P::Ref(r)) = ax.get(2) { self.direction(*r).ok()? } else { Vec3::Z };
                        Box::new(move |p| z.cross(p - o))
                    } else {
                        let (_, v) = self.args(to(2)?, &["VECTOR"]).ok()?;
                        let d = self.direction(Self::refp(v.get(1)?).ok()?).ok()?;
                        Box::new(move |_| -d)
                    };
                    let around = |f: &Frame, p: Vec3| {
                        let l = f.to_local(p);
                        f.dir_to_world(v3(l.x, l.y, 0.0)).try_normalized()
                    };
                    let out = |p: Vec3| match &s {
                        Surface::Plane { frame } => Some(frame.z),
                        Surface::Cylinder { frame, .. } => around(frame, p),
                        Surface::Cone { frame, half_angle, .. } => around(frame, p).map(|r| r * half_angle.dcos() - frame.z * half_angle.dsin()),
                        Surface::Sphere { frame, .. } => Some(p - frame.origin),
                        Surface::Torus { frame, major, .. } => around(frame, p).map(|r| p - frame.origin - r * *major),
                        Surface::Spline(_) => None,
                    };
                    // (On the arc that is swept: a circle about a point of the axis covers the
                    // ball twice, once from each side. A whole one is taken for its first half.)
                    let (t0, t1, back) = self.swept_arc(to(1)?, &c, 0);
                    let best = (0..8).filter_map(|k| {
                        let t = t0 + (t1 - t0) * (k as f64 + 0.5) / 8.0;
                        let (p, step) = (c.eval(t), (c.eval(t + 1e-4) - c.eval(t - 1e-4)) * if back { -1.0 } else { 1.0 });
                        Some((sweep(p).cross(step), out(p)?))
                    }).max_by(|a, b| a.0.length().total_cmp(&b.0.length()))?;
                    Some(best.0.dot(best.1) < 0.0)
                };
                made().unwrap_or(false)
            }
            _ => false,
        }
    }

    /// The part of a swept line or circle that its trims leave, and whether they turn it round.
    fn swept_arc(&self, id: u32, c: &Curve, depth: u32) -> (f64, f64, bool) {
        let whole = (0.0, PI, false);
        let Ok(e) = self.get(id) else { return whole };
        let a = e.parts[0].1.as_slice();
        let of = |k: usize| a.get(k).and_then(|p| Self::refp(p).ok());
        match e.name() {
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "BOUNDED_SURFACE_CURVE" if depth < MAX_DEPTH => {
                of(1).map_or(whole, |b| self.swept_arc(b, c, depth + 1))
            }
            "TRIMMED_CURVE" => {
                let back = a.get(4).is_some_and(|s| !Self::logical(s));
                let Curve::Circle { frame, .. } = c else { return (0.0, PI, back) };
                let at = |k: usize| -> Option<f64> {
                    Self::list(a.get(k)?).ok()?.iter().find_map(|t| match t {
                        P::Ref(r) => {
                            let l = frame.to_local(self.point(*r).ok()?);
                            Some(l.y.datan2(l.x))
                        }
                        P::Typed(_, v) => Some(Self::num(v.first()?).ok()? * self.ang),
                        _ => None,
                    })
                };
                let (Some(p), Some(q)) = (at(2), at(3)) else { return (0.0, PI, back) };
                let (p, q) = if back { (q, p) } else { (p, q) };
                let turn = (q - p).rem_euclid(TAU);
                // (All the way round: its first half.)
                (p, p + if turn < 1e-9 || turn > TAU - 1e-9 { PI } else { turn }, back)
            }
            _ => whole,
        }
    }

    fn special_spline_surface(&self, id: u32) -> R<Surface> {
        let e = self.get(id)?;
        let (kind, a) = if let Some(b) = e.part("BEZIER_SURFACE") {
            ("BEZIER_SURFACE", b)
        } else if let Some(b) = e.part("UNIFORM_SURFACE") {
            ("UNIFORM_SURFACE", b)
        } else if let Some(b) = e.part("QUASI_UNIFORM_SURFACE") {
            ("QUASI_UNIFORM_SURFACE", b)
        } else {
            return self.unsupported(id, "a face's surface");
        };
        let (du, dv, rows_p) = match e.part("B_SPLINE_SURFACE") {
            Some(base) => (Self::num(&base[0])? as usize, Self::num(&base[1])? as usize, &base[2]),
            None => (Self::num(&a[1])? as usize, Self::num(&a[2])? as usize, &a[3]),
        };
        let rows: Vec<Vec<Vec3>> = Self::list(rows_p)?.iter().map(|r| Self::list(r)?.iter().map(|p| self.point(Self::refp(p)?)).collect::<R<Vec<_>>>()).collect::<R<_>>()?;
        let nu = rows.len();
        let nv = rows.first().map_or(0, |r| r.len());
        if du < 1 || dv < 1 || du > MAX_READ_DEG || dv > MAX_READ_DEG || nu <= du || nv <= dv || rows.iter().any(|r| r.len() != nv) {
            return self.unsupported(id, "a face's surface");
        }
        let make_knots = |d: usize, n: usize| -> Vec<f64> {
            match kind {
                "BEZIER_SURFACE" => clamped_knots(d, 0.0, 1.0, &[]),
                "UNIFORM_SURFACE" => (0..n + d + 1).map(|i| i as f64).collect(),
                _ => clamped_knots(d, 0.0, (n - d) as f64, &(1..n - d).map(|i| i as f64).collect::<Vec<_>>()),
            }
        };
        let ku = make_knots(du, nu);
        let kv = make_knots(dv, nv);
        let w: Vec<f64> = match e.part("RATIONAL_B_SPLINE_SURFACE") {
            Some(ra) => Self::list(&ra[0])?.iter().map(|r| Self::list(r)?.iter().map(Self::num).collect::<R<Vec<_>>>()).collect::<R<Vec<_>>>()?.concat(),
            None => Vec::new(),
        };
        if !w.is_empty() && w.len() != nu * nv {
            return err(format!("B-spline surface #{id} has weights that do not match its poles"));
        }
        let ctrl: Vec<Vec3> = rows.concat();
        let (ku, kv, nu, nv, ctrl, w) = clamp_surface(du, dv, ku, kv, nu, nv, ctrl, w);
        let (du, dv, ku, kv, nu, nv, ctrl, w) = self.lower_surface(id, du, dv, ku, kv, nu, nv, ctrl, w)?;
        let same = |p: &dyn Fn(usize) -> Vec3, q: &dyn Fn(usize) -> Vec3, n: usize| (0..n).all(|k| p(k).distance(q(k)) < 1e-7);
        let closed_u = nu > du + 1 && same(&|j| ctrl[j], &|j| ctrl[(nu - 1) * nv + j], nv) && (w.is_empty() || (0..nv).all(|j| (w[j] - w[(nu - 1) * nv + j]).abs() < 1e-12));
        let closed_v = nv > dv + 1 && same(&|i| ctrl[i * nv], &|i| ctrl[i * nv + nv - 1], nu) && (w.is_empty() || (0..nu).all(|i| (w[i * nv] - w[i * nv + nv - 1]).abs() < 1e-12));
        let rescale = |k: Vec<f64>, d: usize, n: usize| {
            let (a, b) = (k[d], k[n]);
            k.iter().map(|x| (x - a) / (b - a) * TAU).collect::<Vec<f64>>()
        };
        let ku = if closed_u { rescale(ku, du, nu) } else { ku };
        let kv = if closed_v { rescale(kv, dv, nv) } else { kv };
        let sp = SplineSurface::new(du, dv, ku, kv, nu, nv, ctrl, w, closed_u, closed_v, 0.0);
        if let Some(pl) = recognize_plane(&sp) {
            return Ok(pl);
        }
        Ok(Surface::Spline(Arc::new(sp)))
    }

    fn spline_surface(&self, id: u32) -> R<Surface> {
        let e = self.get(id)?;
        let (base, rest) = match (e.part("B_SPLINE_SURFACE"), e.part("B_SPLINE_SURFACE_WITH_KNOTS")) {
            (Some(b), Some(k)) => (b, k),
            (None, Some(k)) => (&k[1..], &k[8..]),
            _ => return self.unsupported(id, "a face's surface"),
        };
        let (du, dv) = (Self::num(&base[0])? as usize, Self::num(&base[1])? as usize);
        let rows: Vec<Vec<Vec3>> = Self::list(&base[2])?.iter().map(|r| Self::list(r)?.iter().map(|p| self.point(Self::refp(p)?)).collect::<R<Vec<_>>>()).collect::<R<_>>()?;
        let ku = expand(Self::list(&rest[0])?, Self::list(&rest[2])?)?;
        let kv = expand(Self::list(&rest[1])?, Self::list(&rest[3])?)?;
        let nu = rows.len();
        let nv = rows.first().map_or(0, |r| r.len());
        let w: Vec<f64> = match e.part("RATIONAL_B_SPLINE_SURFACE") {
            Some(a) => Self::list(&a[0])?.iter().map(|r| Self::list(r)?.iter().map(Self::num).collect::<R<Vec<_>>>()).collect::<R<Vec<_>>>()?.concat(),
            None => Vec::new(),
        };
        let max = MAX_READ_DEG;
        if du < 1 || dv < 1 || du > max || dv > max {
            return unsupported(format!("B-spline surface #{id} is of degree {du} x {dv}; Ploceus reads degrees 1 to {max}"));
        }
        if rows.iter().any(|r| r.len() != nv) || ku.len() != nu + du + 1 || kv.len() != nv + dv + 1 || (!w.is_empty() && w.len() != nu * nv) {
            return err(format!("B-spline surface #{id} has knots or weights that do not match its poles"));
        }
        let ctrl: Vec<Vec3> = rows.concat();
        let (ku, kv, nu, nv, ctrl, w) = clamp_surface(du, dv, ku, kv, nu, nv, ctrl, w);
        let (du, dv, ku, kv, nu, nv, ctrl, w) = self.lower_surface(id, du, dv, ku, kv, nu, nv, ctrl, w)?;
        // A surface that closes on itself (first and last rows the same) is made periodic
        // over [0, 2pi], so its seam edges get pcurves on either side.
        let same = |p: &dyn Fn(usize) -> Vec3, q: &dyn Fn(usize) -> Vec3, n: usize| (0..n).all(|k| p(k).distance(q(k)) < 1e-7);
        let closed_u = nu > du + 1 && same(&|j| ctrl[j], &|j| ctrl[(nu - 1) * nv + j], nv) && (w.is_empty() || (0..nv).all(|j| (w[j] - w[(nu - 1) * nv + j]).abs() < 1e-12));
        let closed_v = nv > dv + 1 && same(&|i| ctrl[i * nv], &|i| ctrl[i * nv + nv - 1], nu) && (w.is_empty() || (0..nu).all(|i| (w[i * nv] - w[i * nv + nv - 1]).abs() < 1e-12));
        let rescale = |k: Vec<f64>, d: usize, n: usize| {
            let (a, b) = (k[d], k[n]);
            k.iter().map(|x| (x - a) / (b - a) * TAU).collect::<Vec<f64>>()
        };
        let ku = if closed_u { rescale(ku, du, nu) } else { ku };
        let kv = if closed_v { rescale(kv, dv, nv) } else { kv };
        let sp = SplineSurface::new(du, dv, ku, kv, nu, nv, ctrl, w, closed_u, closed_v, 0.0);
        if let Some(pl) = recognize_plane(&sp) {
            return Ok(pl);
        }
        Ok(Surface::Spline(Arc::new(sp)))
    }

    // ---- topology ----

    fn read(&mut self) -> R<Imported> {
        // Representations, what they hold, and how they are placed in each other.
        let mut ids: Vec<u32> = self.e.keys().copied().collect();
        ids.sort_unstable();
        let solid_kinds = ["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS", "FACETED_BREP", "SHELL_BASED_SURFACE_MODEL"];
        let colours = self.colours();
        let mut solid_colours = Vec::new();
        let mut rep_items: HashMap<u32, (Vec<u32>, Option<u32>)> = HashMap::new();
        let mut up: HashMap<u32, Vec<(u32, Frame)>> = HashMap::new();
        let mut names = Vec::new();
        let mut open_shells = 0;
        let mut same: Vec<(u32, u32)> = Vec::new();
        // Store pending transform relationships so their representation contexts are known.
        let mut pending_rel: Vec<(u32, u32, u32, Result<(u32, u32), u32>)> = Vec::new();
        for &id in &ids {
            let e = &self.e[&id];
            if let Some(a) = e.part("PRODUCT") {
                if let Some(P::Str(s)) = a.first() {
                    names.push(decode_step_str(s));
                }
            }
            if e.name() == "SHELL_BASED_SURFACE_MODEL" || e.name() == "OPEN_SHELL" {
                open_shells += 1;
            }
            // A representation: (name, items, context).
            let rep = e.parts.iter().find(|(n, a)| n.ends_with("REPRESENTATION") && a.len() >= 3 && matches!(a[1], P::List(_)) && matches!(a[2], P::Ref(_)));
            if let Some((_, a)) = rep {
                let items: Vec<u32> = Self::list(&a[1])?.iter().filter_map(|p| Self::refp(p).ok()).collect();
                let ctx = Self::refp(&a[2]).ok();
                // Mapped items place another representation in this one.
                for &it in &items {
                    if let Some(m) = self.e.get(&it).and_then(|x| x.part("MAPPED_ITEM")) {
                        let (_, map) = self.args(Self::refp(&m[1])?, &["REPRESENTATION_MAP"])?;
                        let (origin, child) = (Self::refp(&map[0])?, Self::refp(&map[1])?);
                        let target = Self::refp(&m[2])?;
                        if let (Ok(fo), Ok(ft)) = (self.placement(origin, ctx), self.placement(target, ctx)) {
                            up.entry(child).or_default().push((id, compose(&ft, &inverse(&fo))));
                        }
                    }
                }
                rep_items.insert(id, (items, ctx));
            }
            // A placement of one representation in another.
            if let Some(a) = e.part("REPRESENTATION_RELATIONSHIP").or(e.part("SHAPE_REPRESENTATION_RELATIONSHIP")) {
                if a.len() < 4 {
                    continue;
                }
                let (r1, r2) = (Self::refp(&a[2])?, Self::refp(&a[3])?);
                match e.part("REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION") {
                    Some(t) => {
                        let tid = Self::refp(&t[0])?;
                        if self.get(tid)?.has("CARTESIAN_TRANSFORMATION_OPERATOR_3D") {
                            pending_rel.push((id, r1, r2, Err(tid)));
                        } else {
                            let (_, ida) = self.args(tid, &["ITEM_DEFINED_TRANSFORMATION"])?;
                            let (i1, i2) = (Self::refp(&ida[2])?, Self::refp(&ida[3])?);
                            pending_rel.push((id, r1, r2, Ok((i1, i2))));
                        }
                    }
                    // Without a placement the two describe the same shape in the same place
                    // (writers put either one first).
                    None => same.push((r1, r2)),
                }
            }
        }
        // Representations of the same shape act as one: placements go through any of them.
        let mut group: HashMap<u32, u32> = HashMap::new();
        fn find(g: &mut HashMap<u32, u32>, x: u32) -> u32 {
            let mut r = x;
            for _ in 0..64 {
                match g.get(&r) {
                    Some(&p) if p != r => r = p,
                    _ => break,
                }
            }
            g.insert(x, r);
            r
        }
        for &(a, b) in &same {
            let (ra, rb) = (find(&mut group, a), find(&mut group, b));
            if ra != rb {
                group.insert(ra, rb);
            }
        }
        // What each product is shaped by, to tell which way round a placement is written.
        let shaped: HashMap<u32, u32> = ids.iter().filter_map(|id| self.product_of(*id)).map(|(rep, _, definition)| (definition, find(&mut group, rep))).collect();
        let backwards: std::collections::HashSet<u32> = ids
            .iter()
            .filter_map(|id| {
                let (relation, assembly, part) = self.used_in(*id)?;
                let (_, a) = self.args(relation, &["REPRESENTATION_RELATIONSHIP", "SHAPE_REPRESENTATION_RELATIONSHIP"]).ok()?;
                let (r1, r2) = (find(&mut group, Self::refp(a.get(2)?).ok()?), find(&mut group, Self::refp(a.get(3)?).ok()?));
                let (assembly, part) = (*shaped.get(&assembly)?, *shaped.get(&part)?);
                (r1 != r2 && r1 == assembly && r2 == part).then_some(relation)
            })
            .collect();
        for (relation, r1, r2, xform) in pending_rel {
            let c1 = rep_items.get(&r1).and_then(|x| x.1);
            let c2 = rep_items.get(&r2).and_then(|x| x.1);
            // How what is in rep 1 lies in rep 2: its item 1 lands on item 2 (as OpenCascade
            // and the CAx-IF recommendations read it).
            let t = match xform {
                Ok((i1, i2)) => compose(&self.placement(i2, c2.or(c1))?, &inverse(&self.placement(i1, c1.or(c2))?)),
                Err(op) => self.placement(op, c1.or(c2))?,
            };
            // Rep 1 is the part and rep 2 the assembly, but for writers that put the assembly
            // first (SolidWorks does): what the products say of each other is taken then,
            // or every part would stay where it was drawn.
            let (part, assembly, t) = if backwards.contains(&relation) { (r2, r1, inverse(&t)) } else { (r1, r2, t) };
            up.entry(part).or_default().push((assembly, t));
        }
        let mut up_g: HashMap<u32, Vec<(u32, Frame)>> = HashMap::new();
        // (In the file's order: the copies' names and numbers follow it.)
        let mut in_order: Vec<_> = up.iter().collect();
        in_order.sort_by_key(|x| *x.0);
        for (child, ps) in in_order {
            let c = find(&mut group, *child);
            for (parent, t) in ps {
                let pr = find(&mut group, *parent);
                up_g.entry(c).or_default().push((pr, *t));
            }
        }
        let up = up_g;
        let mut body = Body::default();
        let mut solids = 0;
        let mut parts: Vec<ImportedSolid> = Vec::new();
        let mut done: Vec<(u32, [i64; 9])> = Vec::new();
        let mut any = false;
        let mut skipped: Vec<Skipped> = Vec::new();
        let mut shapes = 0;
        // The products' representations, by group: their names. A solid may also be listed
        // in a representation of something about the part (a shape aspect, a property): that
        // is the same solid again, where nothing places it, not another one.
        let mut product: HashMap<u32, (String, u32)> = HashMap::new();
        for &id in &ids {
            if let Some((rep, name, definition)) = self.product_of(id) {
                product.entry(find(&mut group, rep)).or_insert((name, definition));
            }
        }
        let made_of = self.materials(&ids);
        let is_solid = |r: &Self, i: &u32| r.e.get(i).is_some_and(|x| solid_kinds.iter().any(|k| x.has(k)));
        let mut of_product: std::collections::HashSet<u32> = std::collections::HashSet::new();
        for (rid, (items, _)) in &rep_items {
            if product.contains_key(&find(&mut group, *rid)) {
                of_product.extend(items.iter().copied().filter(|i| is_solid(self, i)));
            }
        }
        for &rid in &ids {
            let Some((items, ctx)) = rep_items.get(&rid).cloned() else { continue };
            let (named, definition) = product.get(&find(&mut group, rid)).cloned().unzip();
            let placed = up.contains_key(&find(&mut group, rid));
            let breps: Vec<u32> = items.iter().copied().filter(|i| is_solid(self, i) && (named.is_some() || placed || !of_product.contains(i))).collect();
            if breps.is_empty() {
                continue;
            }
            any = true;
            // Several solids in one product: their own names, when they tell them apart.
            let own: Vec<String> = breps.iter().map(|b| self.own_name(*b)).collect();
            let by_own = named.as_ref().is_none_or(String::is_empty) || (own.len() > 1 && own.iter().all(|n| !n.is_empty()) && own.iter().any(|n| *n != own[0]));
            let places = self.world_places(find(&mut group, rid), &up, &product);
            let (material, density) = definition.and_then(|d| made_of.get(&d).cloned()).unwrap_or_default();
            if let Some(c) = ctx {
                self.units(c);
            }
            for (k, &b) in breps.iter().enumerate() {
                let name = if by_own { own[k].clone() } else { named.clone().unwrap_or_default() };
                // One that cannot be read does not take the others with it.
                let (found, mut healed, why) = match self.solids_healed(b) {
                    Ok((found, healed)) => (found, healed, None),
                    Err(e) if crate::budget::spent() => return Err(e),
                    Err(e) => (Vec::new(), Vec::new(), Some(e)),
                };
                let colour = self.colour_of(b, &colours);
                for (p, within) in &places {
                    // The same solid at the same spot, turned the same way, through two
                    // routes: once. (The whole frame: two instances at one origin turned
                    // differently are two solids.)
                    let key = (b, [p.origin.x, p.origin.y, p.origin.z, p.x.x, p.x.y, p.x.z, p.z.x, p.z.y, p.z.z].map(|x| (x * 1e6).round() as i64));
                    if done.contains(&key) {
                        continue;
                    }
                    done.push(key);
                    if let Some(why) = &why {
                        skipped.push(Skipped { number: parts.len() + skipped.len() + 1, name: name.clone(), why: why.clone() });
                    }
                    for (n, solid) in found.iter().enumerate() {
                        let placed = solid.placed(p);
                        append(&mut body, &placed);
                        solids += 1;
                        solid_colours.push(colour);
                        parts.push(ImportedSolid {
                            number: parts.len() + skipped.len() + 1,
                            shape: shapes + n,
                            within: within.clone(),
                            material: material.clone(),
                            density,
                            name: name.clone(),
                            body: placed,
                            colour,
                            healed: std::mem::take(&mut healed),
                        });
                    }
                }
                shapes += found.len();
            }
        }
        if !any {
            // Solids not in any representation: read them where they are.
            for &id in &ids {
                if solid_kinds.iter().any(|k| self.e[&id].has(k)) {
                    let colour = self.colour_of(id, &colours);
                    let (found, mut healed) = match self.solids_healed(id) {
                        Ok(x) => x,
                        Err(e) if crate::budget::spent() => return Err(e),
                        Err(why) => {
                            skipped.push(Skipped { number: parts.len() + skipped.len() + 1, name: self.own_name(id), why });
                            continue;
                        }
                    };
                    for solid in found {
                        append(&mut body, &solid);
                        solids += 1;
                        solid_colours.push(colour);
                        let (number, shape) = (parts.len() + skipped.len() + 1, parts.len());
                        parts.push(ImportedSolid { number, shape, name: self.own_name(id), body: solid, colour, healed: std::mem::take(&mut healed), ..Default::default() });
                    }
                }
            }
        }
        if solids == 0 {
            if let Some(s) = skipped.into_iter().next() {
                return Err(s.why);
            }
            return Err(if open_shells > 0 {
                KernelError::new("the STEP file holds only surfaces (open shells), not closed solids").kind(crate::FaultKind::NoSolids).hint("export it again as a solid body")
            } else {
                KernelError::new("the STEP file has no solids in it").kind(crate::FaultKind::NoSolids).hint("export the part as a solid (B-rep) body")
            });
        }
        // Numbered through the file: `face(7)` is one face, not one of each solid.
        if solids > 1 {
            for (i, f) in body.faces.iter_mut().enumerate() {
                f.tag = Tag::new("import", &format!("face({})", i + 1));
            }
        }
        Ok(Imported { body, solids, names, healed: self.heals.borrow().lines(), colours: solid_colours, parts, skipped })
    }

    /// A SHAPE_DEFINITION_REPRESENTATION of a product (not of an aspect of its shape, or of
    /// where an assembly uses it): the representation, the product's name, and its definition.
    fn product_of(&self, id: u32) -> Option<(u32, String, u32)> {
        let a = self.e.get(&id)?.part("SHAPE_DEFINITION_REPRESENTATION")?;
        let at = |id: u32, kind: &[&str], k: usize| -> Option<u32> { Self::refp(self.args(id, kind).ok()?.1.get(k)?).ok() };
        let definition = at(Self::refp(a.first()?).ok()?, &["PRODUCT_DEFINITION_SHAPE"], 2)?;
        let formation = at(definition, &["PRODUCT_DEFINITION", "PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS"], 2)?;
        let product = at(formation, &["PRODUCT_DEFINITION_FORMATION", "PRODUCT_DEFINITION_FORMATION_WITH_SPECIFIED_SOURCE"], 2)?;
        let (_, p) = self.args(product, &["PRODUCT"]).ok()?;
        // Its name, or its number when it has none.
        let name = [1, 0].iter().filter_map(|k| if let Some(P::Str(s)) = p.get(*k) { Some(decode_step_str(s).trim().to_string()) } else { None }).find(|s| !s.is_empty());
        Some((Self::refp(a.get(1)?).ok()?, name.unwrap_or_default(), definition))
    }

    /// A CONTEXT_DEPENDENT_SHAPE_REPRESENTATION, where an assembly uses a part: the relation that
    /// places it, and the definitions of the assembly and of the part.
    fn used_in(&self, id: u32) -> Option<(u32, u32, u32)> {
        let a = self.e.get(&id)?.part("CONTEXT_DEPENDENT_SHAPE_REPRESENTATION")?;
        let (_, shape) = self.args(Self::refp(a.get(1)?).ok()?, &["PRODUCT_DEFINITION_SHAPE"]).ok()?;
        let (_, usage) = self.args(Self::refp(shape.get(2)?).ok()?, &["NEXT_ASSEMBLY_USAGE_OCCURRENCE"]).ok()?;
        Some((Self::refp(a.first()?).ok()?, Self::refp(usage.get(3)?).ok()?, Self::refp(usage.get(4)?).ok()?))
    }

    /// What the products are made of, by their definition: the material's name and its density
    /// (g/cm3), as the CAx-IF recommendations have them (Inventor, SolidWorks, Creo, CATIA and
    /// OpenCascade all write them so), or in a MATERIAL_DESIGNATION.
    fn materials(&self, ids: &[u32]) -> HashMap<u32, (Option<String>, Option<f64>)> {
        let mut out: HashMap<u32, (Option<String>, Option<f64>)> = HashMap::new();
        let said = |p: Option<&P>| if let Some(P::Str(s)) = p { decode_step_str(s).trim().to_string() } else { String::new() };
        // The product's definition, also through its shape.
        let definition = |mut id: u32| {
            for _ in 0..4 {
                let e = self.e.get(&id)?;
                if e.has("PRODUCT_DEFINITION") || e.has("PRODUCT_DEFINITION_WITH_ASSOCIATED_DOCUMENTS") {
                    return Some(id);
                }
                id = Self::refp(e.part("PRODUCT_DEFINITION_SHAPE")?.get(2)?).ok()?;
            }
            None
        };
        for id in ids {
            let e = &self.e[id];
            if let Some(a) = e.part("MATERIAL_DESIGNATION") {
                let name = said(a.first());
                for d in a.get(1).and_then(|l| Self::list(l).ok()).unwrap_or_default() {
                    if let (Some(d), false) = (Self::refp(d).ok().and_then(definition), name.is_empty()) {
                        out.entry(d).or_default().0.get_or_insert(name.clone());
                    }
                }
            }
            let Some(a) = e.part("PROPERTY_DEFINITION_REPRESENTATION") else { continue };
            let of = |k: usize| a.get(k).and_then(|p| Self::refp(p).ok()).and_then(|r| self.e.get(&r));
            let (Some(prop), Some(rep)) = (of(0).and_then(|e| e.part("PROPERTY_DEFINITION")), of(1)) else { continue };
            if !said(prop.first()).to_ascii_lowercase().contains("material") {
                continue;
            }
            let Some(d) = prop.get(2).and_then(|p| Self::refp(p).ok()).and_then(definition) else { continue };
            let Some((_, items)) = rep.parts.iter().find(|(n, a)| n.ends_with("REPRESENTATION") && a.len() >= 2) else { continue };
            for it in Self::list(&items[1]).unwrap_or_default() {
                let Some(it) = Self::refp(it).ok().and_then(|i| self.e.get(&i)) else { continue };
                if let Some(x) = it.part("DESCRIPTIVE_REPRESENTATION_ITEM") {
                    // Its name, in the first place or (behind the word "material name") in the second.
                    let (first, second) = (said(x.first()), said(x.get(1)));
                    let label = matches!(first.to_ascii_lowercase().as_str(), "" | "name" | "material" | "material name");
                    let name = if label { second } else { first };
                    if !name.is_empty() {
                        out.entry(d).or_default().0.get_or_insert(name);
                    }
                } else if let Some(x) = it.part("MEASURE_REPRESENTATION_ITEM").or(it.part("MEASURE_WITH_UNIT"))
                    && (said(items.first()).to_ascii_lowercase().contains("density") || said(prop.get(1)).to_ascii_lowercase().contains("density"))
                    && let Some(v) = x.iter().find_map(|p| Self::num(p).ok())
                {
                    let unit = x.iter().rev().find_map(|p| Self::refp(p).ok()).and_then(|u| self.density_unit(u));
                    let v = match unit {
                        Some(f) => v * f,
                        // (Inventor's unit is of no dimension. The number tells: g/cm3, kg/m3, kg/mm3.)
                        None if v >= 30.0 => v / 1000.0,
                        None if v < 1e-3 => v * 1e6,
                        None => v,
                    };
                    if v > 1e-3 && v < 25.0 {
                        out.entry(d).or_default().1.get_or_insert(v);
                    }
                }
            }
        }
        out
    }

    /// g/cm3 in one of a unit of mass by volume.
    fn density_unit(&self, id: u32) -> Option<f64> {
        let (mut f, mut mass, mut length) = (1.0, 0.0, 0.0);
        for el in Self::list(self.e.get(&id)?.part("DERIVED_UNIT")?.first()?).ok()? {
            let a = self.e.get(&Self::refp(el).ok()?)?.part("DERIVED_UNIT_ELEMENT")?;
            let (unit, n) = (Self::refp(a.first()?).ok()?, Self::num(a.get(1)?).ok()?);
            if let Some(("LENGTH", mm)) = self.unit(unit, 0) {
                length += n;
                f *= (mm / 10.0).dpowf(n);
            } else {
                mass += n;
                f *= self.grams(unit, 0)?.dpowf(n);
            }
        }
        (mass == 1.0 && length == -3.0).then_some(f)
    }

    fn grams(&self, id: u32, depth: u32) -> Option<f64> {
        let e = self.e.get(&id)?;
        if let Some(a) = e.part("SI_UNIT") {
            return Some(match a.first() {
                Some(P::Enum(p)) if p.eq_ignore_ascii_case("KILO") => 1e3,
                Some(P::Enum(p)) if p.eq_ignore_ascii_case("MILLI") => 1e-3,
                Some(P::Enum(p)) if p.eq_ignore_ascii_case("MEGA") => 1e6,
                _ => 1.0,
            });
        }
        let m = self.e.get(&Self::refp(e.part("CONVERSION_BASED_UNIT")?.get(1)?).ok()?)?.parts.first()?.1.as_slice();
        (depth < 4).then_some(())?;
        Some(Self::num(m.first()?).ok()? * self.grams(Self::refp(m.get(1)?).ok()?, depth + 1)?)
    }

    /// The name a solid has of its own (`MANIFOLD_SOLID_BREP('Lid',…)`), often empty.
    fn own_name(&self, id: u32) -> String {
        let of = |a: &[P]| if let Some(P::Str(s)) = a.first() { decode_step_str(s).trim().to_string() } else { String::new() };
        let Some(e) = self.e.get(&id) else { return String::new() };
        let own = e.parts.iter().find(|(n, _)| solid_kind(n)).map(|p| of(&p.1)).unwrap_or_default();
        if own.is_empty() { e.part("REPRESENTATION_ITEM").map(|a| of(a)).unwrap_or_default() } else { own }
    }

    /// The solids of a B-rep, or of a surface model's closed shells.
    /// The solids of an item, and what was mended in them.
    fn solids_healed(&mut self, id: u32) -> R<(Vec<Body>, Vec<String>)> {
        let before = std::mem::take(&mut *self.heals.borrow_mut());
        let found = self.solids_of(id);
        let here = std::mem::replace(&mut *self.heals.borrow_mut(), before);
        self.heals.borrow_mut().merge(&here);
        Ok((found?, here.lines()))
    }

    fn solids_of(&mut self, id: u32) -> R<Vec<Body>> {
        if self.get(id)?.has("SHELL_BASED_SURFACE_MODEL") {
            return Ok(self.surface_model(id)?.0);
        }
        Ok(vec![self.solid(id)?])
    }

    /// Colours given to items by STYLED_ITEMs (a surface fill colour), by item.
    fn colours(&self) -> HashMap<u32, [f64; 3]> {
        let mut out = HashMap::new();
        let mut ids: Vec<u32> = self.e.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let e = &self.e[&id];
            let Some(a) = e.parts.iter().find(|(n, a)| n.ends_with("STYLED_ITEM") && a.len() >= 3).map(|p| &p.1) else { continue };
            let Ok(item) = Self::refp(&a[2]) else { continue };
            let Ok(styles) = Self::list(&a[1]) else { continue };
            for st in styles {
                if let Some(c) = Self::refp(st).ok().and_then(|st| self.find_colour(st, 0)) {
                    out.entry(item).or_insert(c);
                    break;
                }
            }
        }
        out
    }

    /// The first surface colour under a presentation style (curve styles left out).
    fn find_colour(&self, id: u32, depth: u32) -> Option<[f64; 3]> {
        if depth > 10 {
            return None;
        }
        let e = self.e.get(&id)?;
        let (n, a) = (e.name(), e.parts[0].1.as_slice());
        match n {
            "COLOUR_RGB" => Some([Self::num(a.get(1)?).ok()?, Self::num(a.get(2)?).ok()?, Self::num(a.get(3)?).ok()?]),
            "DRAUGHTING_PRE_DEFINED_COLOUR" => {
                let P::Str(name) = a.first()? else { return None };
                Some(match name.to_ascii_lowercase().as_str() {
                    "red" => [1.0, 0.0, 0.0],
                    "green" => [0.0, 1.0, 0.0],
                    "blue" => [0.0, 0.0, 1.0],
                    "yellow" => [1.0, 1.0, 0.0],
                    "magenta" => [1.0, 0.0, 1.0],
                    "cyan" => [0.0, 1.0, 1.0],
                    "black" => [0.0, 0.0, 0.0],
                    "white" => [1.0, 1.0, 1.0],
                    _ => return None,
                })
            }
            "CURVE_STYLE" | "POINT_STYLE" | "TEXT_STYLE" => None,
            _ => {
                let mut refs = Vec::new();
                fn walk(p: &P, out: &mut Vec<u32>) {
                    match p {
                        P::Ref(r) => out.push(*r),
                        P::List(l) | P::Typed(_, l) => l.iter().for_each(|x| walk(x, out)),
                        _ => {}
                    }
                }
                for (_, args) in &e.parts {
                    args.iter().for_each(|x| walk(x, &mut refs));
                }
                refs.into_iter().find_map(|r| self.find_colour(r, depth + 1))
            }
        }
    }

    /// A solid's colour: its own, its shell's, or the one most of its faces have.
    fn colour_of(&self, id: u32, colours: &HashMap<u32, [f64; 3]>) -> Option<[f64; 3]> {
        if let Some(c) = colours.get(&id) {
            return Some(*c);
        }
        let e = self.get(id).ok()?;
        let shell = Self::refp(e.parts.iter().find(|(n, _)| solid_kind(n))?.1.get(1)?).ok()?;
        if let Some(c) = colours.get(&shell) {
            return Some(*c);
        }
        let shells: Vec<u32> = match self.get(shell).ok()?.part("CLOSED_SHELL").or(self.get(shell).ok()?.part("OPEN_SHELL")) {
            Some(_) => vec![shell],
            None => Self::list(e.parts[0].1.get(1)?).ok()?.iter().filter_map(|p| Self::refp(p).ok()).collect(),
        };
        let mut count: Vec<([f64; 3], usize)> = Vec::new();
        for s in shells {
            let Some(sa) = self.get(s).ok().and_then(|x| x.part("CLOSED_SHELL").or(x.part("OPEN_SHELL"))) else { continue };
            for f in Self::list(&sa[1]).ok()? {
                if let Some(c) = Self::refp(f).ok().and_then(|f| colours.get(&f)) {
                    match count.iter_mut().find(|x| x.0 == *c) {
                        Some(x) => x.1 += 1,
                        None => count.push((*c, 1)),
                    }
                }
            }
        }
        count.into_iter().max_by_key(|x| x.1).map(|x| x.0)
    }

    /// A placement for an assembly transform, in millimetres.
    fn placement(&self, id: u32, ctx: Option<u32>) -> R<Frame> {
        let mut r = Reader::new(self.e);
        if let Some(c) = ctx {
            r.units(c);
        } else {
            // The file's own length unit: that of the first context that declares one.
            let mut ids: Vec<&u32> = self.e.keys().collect();
            ids.sort_unstable();
            for id in ids {
                if self.e[id].has("GLOBAL_UNIT_ASSIGNED_CONTEXT") {
                    r.units(*id);
                    break;
                }
            }
        }
        match self.get(id)?.name() {
            "AXIS2_PLACEMENT_3D" => r.axis(id),
            "CARTESIAN_TRANSFORMATION_OPERATOR_3D" => {
                let (_, a) = self.args(id, &["CARTESIAN_TRANSFORMATION_OPERATOR_3D"])?;
                // (name, description, axis1, axis2, local_origin, scale, axis3)
                let o = r.point(Self::refp(&a[4])?)?;
                let scale = match a.get(5) {
                    Some(P::Num(s)) => *s,
                    Some(P::Typed(_, x)) if x.len() == 1 => Self::num(&x[0])?,
                    _ => 1.0,
                };
                if (scale - 1.0).abs() > 1e-6 {
                    return unsupported(format!("assembly placement #{id} scales geometry by {scale}; Ploceus imports rigid placements only"));
                }
                let x = match a.get(2) {
                    Some(P::Ref(ax1)) => r.direction(*ax1)?,
                    _ => Vec3::X,
                };
                let z = match a.get(6) {
                    Some(P::Ref(ax3)) => r.direction(*ax3)?,
                    _ => match a.get(3) {
                        Some(P::Ref(ax2)) => x.cross(r.direction(*ax2)?).try_normalized().unwrap_or(Vec3::Z),
                        _ => Vec3::Z,
                    },
                };
                Ok(Frame::new(o, z, x))
            }
            n => unsupported(format!("assembly placement #{id} is a {n}; Ploceus reads AXIS2_PLACEMENT_3D placements")),
        }
    }

    /// Where a representation's shapes go in the world: one frame per route up the
    /// assembly to a representation nothing places, with the assemblies on the way (the
    /// outermost first).
    fn world_places(&self, rid: u32, up: &HashMap<u32, Vec<(u32, Frame)>>, product: &HashMap<u32, (String, u32)>) -> Vec<(Frame, Vec<String>)> {
        let mut out = Vec::new();
        let mut stack = vec![(rid, Frame::WORLD, 0u32, Vec::<String>::new())];
        while let Some((r, f, depth, within)) = stack.pop() {
            match up.get(&r) {
                Some(ps) if depth < 32 => {
                    for (parent, t) in ps {
                        let mut within = within.clone();
                        if let Some((name, _)) = product.get(parent).filter(|p| !p.0.is_empty()) {
                            within.insert(0, name.clone());
                        }
                        stack.push((*parent, compose(t, &f), depth + 1, within));
                    }
                }
                _ => out.push((f, within)),
            }
            if out.len() > 10_000 {
                break;
            }
        }
        out
    }

    /// One solid (its outer shell and any voids) as a body in the file's coordinates.
    fn solid(&mut self, id: u32) -> R<Body> {
        let e = self.get(id)?;
        let mut shells: Vec<(u32, bool)> = Vec::new();
        if let Some(a) = e.part("BREP_WITH_VOIDS") {
            shells.push((Self::refp(&a[1])?, true));
            for v in Self::list(&a[2])? {
                let vid = Self::refp(v)?;
                match self.get(vid)?.part("ORIENTED_CLOSED_SHELL") {
                    Some(o) => shells.push((Self::refp(&o[2])?, Self::logical(&o[3]))),
                    None => shells.push((vid, false)),
                }
            }
        } else {
            let a = e.part("MANIFOLD_SOLID_BREP").or(e.part("FACETED_BREP")).unwrap();
            let sid = Self::refp(&a[1])?;
            match self.get(sid)?.part("ORIENTED_CLOSED_SHELL") {
                Some(o) => shells.push((Self::refp(&o[2])?, Self::logical(&o[3]))),
                None => shells.push((sid, true)),
            }
        }
        self.shells_solid(id, &shells, false)
    }

    /// The shells of a surface model (SHELL_BASED_SURFACE_MODEL) that close up, each read as
    /// a solid; and how many did not.
    fn surface_model(&mut self, id: u32) -> R<(Vec<Body>, usize)> {
        let (_, a) = self.args(id, &["SHELL_BASED_SURFACE_MODEL"])?;
        let mut out = Vec::new();
        let mut open = 0;
        for s in Self::list(&a[1])? {
            let sid = Self::refp(s)?;
            let e = self.get(sid)?;
            let (sid, sense) = match e.part("ORIENTED_CLOSED_SHELL").or(e.part("ORIENTED_OPEN_SHELL")) {
                Some(o) => (Self::refp(&o[2])?, Self::logical(&o[3])),
                None => (sid, true),
            };
            let saved = self.heals.borrow().clone();
            match self.shells_solid(sid, &[(sid, sense)], true) {
                Ok(b) => {
                    self.heal(Kind::SurfaceModel, sid, 0.0);
                    out.push(b);
                }
                Err(_) => {
                    // Left out, but said: geometry is not dropped silently.
                    *self.heals.borrow_mut() = saved;
                    self.heal(Kind::OpenLeftOut, sid, 0.0);
                    open += 1;
                }
            }
        }
        Ok((out, open))
    }

    /// Build a solid from its shells (the outer one first), splitting spherical faces over a
    /// pole and adding seams to seamless round faces, rebuilding until none remain.
    fn shells_solid(&mut self, id: u32, shells: &[(u32, bool)], open_ok: bool) -> R<Body> {
        self.find_gaps(shells);
        self.big_spheres.clear();
        let saved = self.heals.borrow().clone();
        let mut turned: Vec<u32> = Vec::new();
        // The solid with every face as written, once that turned out not to be sound.
        let mut as_written: Option<(R<Body>, Heals)> = None;
        let face_count: usize = shells.iter().filter_map(|&(sid, _)| {
            let (_, a) = self.args(sid, &["CLOSED_SHELL", "OPEN_SHELL"]).ok()?;
            Some(Self::list(&a[1]).ok()?.len())
        }).sum();
        let max_tries = 64 + face_count * 4;
        for _ in 0..max_tries {
            let mut b = Builder { turned_spheres: turned.clone(), max_face_dev: self.max_face_dev(), ..Builder::default() };
            match self.build_shells(&mut b, id, shells, open_ok) {
                Ok(()) => {
                    // Spherical faces that go round most of their ball are read as the file
                    // has them. When one of them then runs through or over other faces, it is
                    // its orientation flag that is wrong: read again with it turned over, and
                    // keep that if it makes a sound solid.
                    let face_ids = b.face_ids.clone();
                    b.touching = !self.touching.is_empty();
                    if b.touching {
                        for e in &self.touching {
                            self.heal(Kind::Touching, *e, 0.0);
                        }
                    }
                    let done = b.finish(id, &self.heals);
                    let wrong = match &done {
                        _ if self.big_spheres.is_empty() && as_written.is_none() => return done,
                        Ok(s) => misread_spheres(s, &face_ids, &self.big_spheres),
                        Err(_) => Some(self.big_spheres.iter().copied().collect()),
                    };
                    let Some(wrong) = wrong else { return done };
                    if as_written.is_none() {
                        as_written = Some((done, self.heals.borrow().clone()));
                    }
                    // (None left to turn over, or turned over already: no other try would differ.)
                    if wrong.iter().all(|f| turned.contains(f)) {
                        break;
                    }
                    for f in &wrong {
                        self.plans.remove(f);
                        self.big_spheres.remove(f);
                    }
                    for cuts in self.cuts.values_mut() {
                        cuts.retain(|c| !wrong.contains(&c.face));
                    }
                    turned.extend(wrong);
                    *self.heals.borrow_mut() = saved.clone();
                }
                Err(e) if b.retry => {
                    let _ = e;
                    *self.heals.borrow_mut() = saved.clone();
                }
                Err(_) if as_written.is_some() => break,
                Err(e) => return Err(e),
            }
        }
        if let Some((done, heals)) = as_written {
            *self.heals.borrow_mut() = heals;
            return done;
        }
        err(format!("solid #{id} needed too many face splits or synthetic seams (more than {max_tries})"))
    }

    fn build_shells(&mut self, b: &mut Builder, id: u32, shells: &[(u32, bool)], open_ok: bool) -> R<()> {
        let mut saw_retry = false;
        for &(sid, sense) in shells {
            let (kind, a) = self.args(sid, &["CLOSED_SHELL", "OPEN_SHELL"])?;
            if kind == "OPEN_SHELL" && !open_ok {
                return err(format!("solid #{id} is bounded by an open shell (#{sid}): it is not closed"));
            }
            let shell = b.body.add_shell();
            let faces = Self::list(&a[1])?;
            for f in faces {
                let fid = Self::refp(f)?;
                let res = self.face(b, shell, fid, sense);
                match res {
                    Ok(Some((surf, face_sense))) => {
                        if saw_retry {
                            continue;
                        }
                        // A whole ball or ring, bounded only by its seams: Ploceus's spheres
                        // and tori are built in pieces, so build it as Ploceus would.
                        let (frame, profile) = match surf {
                            Surface::Sphere { frame, radius: r } => (
                                frame,
                                Profile { outer: ProfileLoop { segs: vec![Seg::Arc { c: v2(0.0, 0.0), r, a0: -PI / 2.0, sweep: PI, role: "side".into() }, Seg::Line { a: v2(0.0, r), b: v2(0.0, -r), role: "axis".into() }] }, holes: Vec::new() },
                            ),
                            Surface::Torus { frame, major, minor } => (frame, Profile { outer: crate::profile::circle_loop(v2(major, 0.0), minor, "side"), holes: Vec::new() }),
                            _ => unreachable!(),
                        };
                        let mut whole = crate::revolve::revolve(&frame, &profile, TAU, &crate::revolve::RevolveNames::new("import"))?;
                        if !sense || !face_sense {
                            for f_i in 0..whole.faces.len() {
                                crate::step_heal::flip_face(&mut whole, crate::topo::FaceId(f_i as u32));
                            }
                        }
                        if faces.len() == 1 {
                            b.body.shells.pop();
                            crate::text::append(&mut b.body, &whole);
                        } else {
                            let from = b.body.shells.len();
                            crate::text::append(&mut b.body, &whole);
                            b.pieces.extend((from..b.body.shells.len()).map(|n| (n, shell.ix())));
                        }
                        b.face_ids.resize(b.body.faces.len(), fid);
                    }
                    Ok(None) => {}
                    Err(_) if b.retry => {
                        saw_retry = true;
                        b.retry = false;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        if saw_retry {
            b.retry = true;
            return Err(KernelError::new("rebuilding solid with planned face splits/seams"));
        }
        Ok(())
    }

    /// The vertex a vertex of the file stands for (itself unless it was found written twice).
    fn root(&self, mut v: u32) -> u32 {
        for _ in 0..64 {
            match self.valias.get(&v) {
                Some(&w) if w != v => v = w,
                _ => break,
            }
        }
        v
    }

    fn join_vertices(&mut self, a: u32, b: u32) {
        let (ra, rb) = (self.root(a), self.root(b));
        if ra != rb {
            self.valias.insert(ra.max(rb), ra.min(rb));
        }
    }

    /// Gaps in a solid's boundary, mended before it is built: a face boundary whose edges do
    /// not meet at one vertex but at two a hair apart (joined as one), and an edge written
    /// twice, once for each face, each used once (the second read as the first). A file
    /// without gaps is left as it is: in it every boundary meets itself and every edge has
    /// two faces.
    fn find_gaps(&mut self, shells: &[(u32, bool)]) {
        // Each face's loops as (edge, forward) uses, with each edge's vertices.
        let mut loops: Vec<Vec<(u32, bool)>> = Vec::new();
        let mut uses: HashMap<u32, usize> = HashMap::new();
        for &(sid, _) in shells {
            let Ok((_, a)) = self.args(sid, &["CLOSED_SHELL", "OPEN_SHELL"]) else { continue };
            let Ok(faces) = Self::list(&a[1]) else { continue };
            for f in faces {
                let Ok(fid) = Self::refp(f) else { continue };
                let Ok((_, fa)) = self.args(fid, &["ADVANCED_FACE", "FACE_SURFACE", "FACE"]) else { continue };
                let Ok(bounds) = Self::list(&fa[1]) else { continue };
                for bd in bounds {
                    let Some((_, ba)) = Self::refp(bd).ok().and_then(|b| self.args(b, &["FACE_OUTER_BOUND", "FACE_BOUND"]).ok()) else { continue };
                    let Some(le) = Self::refp(&ba[1]).ok().and_then(|l| self.get(l).ok()) else { continue };
                    let Some(es) = le.part("EDGE_LOOP").and_then(|x| x.get(1)).and_then(|x| Self::list(x).ok()) else { continue };
                    let mut lp = Vec::new();
                    for oe in es {
                        let Some((_, o)) = Self::refp(oe).ok().and_then(|o| self.args(o, &["ORIENTED_EDGE"]).ok()) else { continue };
                        let Ok(ec) = Self::refp(&o[3]) else { continue };
                        if self.degenerate(ec) {
                            continue;
                        }
                        *uses.entry(ec).or_default() += 1;
                        lp.push((ec, Self::logical(&o[4])));
                    }
                    loops.push(lp);
                }
            }
        }
        self.touching = uses.iter().filter(|u| *u.1 > 2).map(|u| *u.0).collect();
        let ends = |r: &Self, ec: u32| -> Option<(u32, u32)> {
            let (_, ea) = r.args(ec, &["EDGE_CURVE"]).ok()?;
            Some((Self::refp(&ea[1]).ok()?, Self::refp(&ea[2]).ok()?))
        };
        // Boundaries that do not meet themselves.
        for lp in &loops {
            let n = lp.len();
            for k in 0..n {
                let (Some(e0), Some(e1)) = (ends(self, lp[k].0), ends(self, lp[(k + 1) % n].0)) else { continue };
                let end = if lp[k].1 { e0.1 } else { e0.0 };
                let start = if lp[(k + 1) % n].1 { e1.0 } else { e1.1 };
                if self.root(end) == self.root(start) {
                    continue;
                }
                let (Ok(p), Ok(q)) = (self.vertex_point(end), self.vertex_point(start)) else { continue };
                let d = p.distance(q);
                if d <= VERTEX_GAP {
                    self.join_vertices(end, start);
                    self.heal(Kind::VertexJoin, start.max(end), d);
                }
            }
        }
        // Edges used once, written twice (spatial hash on midpoint -> O(n) with no cap).
        let once: Vec<u32> = {
            let mut v: Vec<u32> = uses.iter().filter(|(_, n)| **n == 1).map(|(e, _)| *e).collect();
            v.sort_unstable();
            v
        };
        if once.len() < 2 {
            return;
        }
        let geo: Vec<Option<(Curve, f64, f64, bool, (u32, Vec3), (u32, Vec3))>> = once.iter().map(|&ec| self.edge_geom(ec).ok()).collect();
        let cell = (VERTEX_GAP * 4.0).max(1e-3);
        let bucket = |p: Vec3| ((p.x / cell).floor() as i64, (p.y / cell).floor() as i64, (p.z / cell).floor() as i64);
        let mut grid: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::with_capacity(once.len());
        for (i, g) in geo.iter().enumerate() {
            if let Some((ci, ti0, ti1, _, (ai, pai), (zi, pzi))) = g {
                if pai.distance(*pzi) < 10.0 * VERTEX_GAP && ai != zi {
                    continue;
                }
                let mid = ci.eval(0.5 * (ti0 + ti1));
                grid.entry(bucket(mid)).or_default().push(i);
            }
        }
        let mut taken = vec![false; once.len()];
        for i in 0..once.len() {
            if taken[i] {
                continue;
            }
            let Some((ci, ti0, ti1, same_i, (ai, pai), (zi, pzi))) = &geo[i] else { continue };
            if pai.distance(*pzi) < 10.0 * VERTEX_GAP && ai != zi {
                continue;
            }
            let mid = ci.eval(0.5 * (ti0 + ti1));
            let (bx, by, bz) = bucket(mid);
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        let Some(cands) = grid.get(&(bx + dx, by + dy, bz + dz)) else { continue };
                        for &j in cands {
                            if j <= i || taken[j] {
                                continue;
                            }
                            let Some((cj, tj0, tj1, same_j, (aj, paj), (zj, pzj))) = &geo[j] else { continue };
                            // Same ends (either way round), within the gap.
                            let fwd = paj.distance(*pai) <= VERTEX_GAP && pzj.distance(*pzi) <= VERTEX_GAP;
                            let rev = paj.distance(*pzi) <= VERTEX_GAP && pzj.distance(*pai) <= VERTEX_GAP;
                            if !fwd && !rev {
                                continue;
                            }
                            // Along the same curve: our points near theirs.
                            let mut worst: f64 = 0.0;
                            let on = (1..8).all(|k| {
                                let f = k as f64 / 8.0;
                                let p = cj.eval(tj0 + (tj1 - tj0) * f);
                                let q = ci.eval(if fwd { ti0 + (ti1 - ti0) * f } else { ti1 - (ti1 - ti0) * f });
                                let d = p.distance(q).min(on_edge(ci, *ti0, *ti1, p));
                                worst = worst.max(d);
                                d <= VERTEX_GAP
                            });
                            if !on || (ai == zi) != (aj == zj) {
                                continue;
                            }
                            taken[i] = true;
                            taken[j] = true;
                            if fwd {
                                self.join_vertices(*ai, *aj);
                                self.join_vertices(*zi, *zj);
                            } else {
                                self.join_vertices(*ai, *zj);
                                self.join_vertices(*zi, *aj);
                            }
                            let gap = worst.max(paj.distance(if fwd { *pai } else { *pzi })).max(pzj.distance(if fwd { *pzi } else { *pai }));
                            let dir_i = *same_i;
                            let dir_j = *same_j;
                            self.ealias.insert(once[j], (once[i], (dir_i == dir_j) == fwd));
                            self.heal(Kind::EdgeJoin, once[j], gap);
                            break 'search;
                        }
                    }
                }
            }
        }
    }

    /// Is this edge of no length (a pole or apex written as an edge from a vertex to itself)?
    fn degenerate(&self, ec: u32) -> bool {
        let Ok((_, ea)) = self.args(ec, &["EDGE_CURVE"]) else { return false };
        let (Ok(v1), Ok(v2)) = (Self::refp(&ea[1]), Self::refp(&ea[2])) else { return false };
        let (Ok(p1), Ok(p2)) = (self.vertex_point(v1), self.vertex_point(v2)) else { return false };
        if p1.distance(p2) > 1e-7 {
            return false;
        }
        let Ok(c) = Self::refp(&ea[3]).and_then(|c| self.curve(c)) else { return false };
        match c {
            Curve::Line { .. } => true,
            Curve::Circle { radius, .. } => radius < 1e-7,
            Curve::Spline(s) => s.ctrl.iter().all(|q| q.distance(p1) < 1e-7),
            Curve::Section(_) => false,
        }
    }

    /// Add a face to the shell; a whole sphere or torus (no edges but its seams) is
    /// returned, with its sense, for the caller to build.
    fn face(&mut self, b: &mut Builder, shell: ShellId, fid: u32, shell_sense: bool) -> R<Option<(Surface, bool)>> {
        let (_, a) = self.args(fid, &["ADVANCED_FACE", "FACE_SURFACE", "FACE"])?;
        let bounds = Self::list(&a[1])?;
        let looks_back = a.get(2).and_then(|s| Self::refp(s).ok()).is_some_and(|s| self.looks_back(s, 0));
        let sense = (a.get(3).is_none_or(Self::logical) == shell_sense) != looks_back;
        // Loops: each a list of (edge curve id, forward along it), and whether it is the outer one.
        let mut loops: Vec<(Vec<(u32, bool)>, bool)> = Vec::new();
        let mut poly_loops: Vec<Vec<Vec3>> = Vec::new();
        for bd in bounds {
            let bid = Self::refp(bd)?;
            let (kind, ba) = self.args(bid, &["FACE_OUTER_BOUND", "FACE_BOUND"])?;
            let lid = Self::refp(&ba[1])?;
            let orient = Self::logical(&ba[2]) == shell_sense;
            let le = self.get(lid)?;
            match le.name() {
                "EDGE_LOOP" => {
                    let mut uses = Vec::new();
                    for oe in Self::list(&le.parts[0].1[1])? {
                        let (_, o) = self.args(Self::refp(oe)?, &["ORIENTED_EDGE"])?;
                        let ec = Self::refp(&o[3])?;
                        // An edge of no length (a pole written as an edge): left out.
                        if self.degenerate(ec) {
                            self.heal(Kind::Degenerate, ec, 0.0);
                            continue;
                        }
                        uses.push((ec, Self::logical(&o[4])));
                    }
                    if !orient {
                        uses.reverse();
                        for u in &mut uses {
                            u.1 = !u.1;
                        }
                    }
                    // Along an edge and straight back: a slit in the face, where another surface
                    // touches it. The face goes on across it.
                    while uses.len() > 1
                        && let Some(k) = (0..uses.len()).find(|&k| {
                            let (x, y) = (uses[k], uses[(k + 1) % uses.len()]);
                            x.0 == y.0 && x.1 != y.1 && self.touching.contains(&x.0)
                        })
                    {
                        self.heal(Kind::Touching, uses[k].0, 0.0);
                        let next = (k + 1) % uses.len();
                        uses.remove(k.max(next));
                        uses.remove(k.min(next));
                    }
                    if !uses.is_empty() {
                        self.fix_loop_orient(&mut uses, fid);
                        loops.push((uses, kind == "FACE_OUTER_BOUND"));
                    }
                }
                "POLY_LOOP" => {
                    let mut pts: Vec<Vec3> = Self::list(&le.parts[0].1[1])?.iter().map(|p| self.point(Self::refp(p)?)).collect::<R<_>>()?;
                    if !orient {
                        pts.reverse();
                    }
                    poly_loops.push(pts);
                }
                // A loop of one vertex (a cone's apex, a sphere's pole): no edges.
                "VERTEX_LOOP" => {}
                _ => return self.unsupported(lid, "a face's boundary"),
            }
        }
        // Points of the face, for surfaces with unbounded directions.
        let mut near = Vec::new();
        let swept = a.get(2).and_then(|s| self.get(Self::refp(s).ok()?).ok()).is_some_and(|s| s.has("SURFACE_OF_LINEAR_EXTRUSION"));
        for (uses, _) in &loops {
            for (ec, _) in uses {
                let (_, ea) = self.args(*ec, &["EDGE_CURVE"])?;
                for v in [&ea[1], &ea[2]] {
                    near.push(self.vertex_point(Self::refp(v)?)?);
                }
                // An extruded surface is made as long as its face: a side that bulges past its
                // corners counts.
                if swept && let Ok((c, t0, t1, ..)) = self.edge_geom(*ec) {
                    near.extend((1..8).map(|k| c.eval(t0 + (t1 - t0) * k as f64 / 8.0)));
                }
            }
        }
        near.extend(poly_loops.iter().flatten());
        let sid_step = Self::refp(a.get(2).ok_or_else(|| KernelError::new(format!("face #{fid} has no surface")))?)?;
        let mut surf = self.surface(sid_step, &near)?;
        let turned = match (&surf, self.turns.get(&fid)) {
            (Surface::Sphere { frame, radius }, Some(axis)) => {
                surf = Surface::Sphere { frame: Frame::new(frame.origin, *axis, axis.any_perpendicular()), radius: *radius };
                true
            }
            (Surface::Cone { frame, radius, half_angle }, _) => match far_nappe(frame, *radius, *half_angle, &near) {
                Some(c) => {
                    surf = c;
                    true
                }
                None => false,
            },
            _ => false,
        };
        // A whole sphere or torus bounded only by its seams: Ploceus's face with no loops.
        let all_seams = !loops.is_empty()
            && poly_loops.is_empty()
            && matches!(surf, Surface::Sphere { .. } | Surface::Torus { .. })
            && loops.iter().flat_map(|l| &l.0).all(|(e, _)| loops.iter().flat_map(|l| &l.0).filter(|(x, _)| x == e).count() == 2);
        if all_seams || (loops.is_empty() && poly_loops.is_empty()) {
            if !matches!(surf, Surface::Sphere { .. } | Surface::Torus { .. }) {
                return err(format!("face #{fid} has no boundary"));
            }
            return Ok(Some((surf, sense)));
        }
        if self.plans.contains_key(&fid) {
            self.split_face(b, shell, fid, sense, &loops)?;
            return Ok(None);
        }
        let sid = if turned { b.body.add_surface(surf.clone()) } else { *b.surfs.entry(sid_step).or_insert_with(|| b.body.add_surface(surf.clone())) };
        if self.seams.contains_key(&fid) {
            self.seam_face(b, shell, sid, &surf, fid, sense, &loops)?;
            return Ok(None);
        }
        // Edges, made the first time a loop uses them.
        let mut uv_loops: Vec<(Vec<(EdgeId, bool)>, bool)> = Vec::new();
        for (uses, outer) in &loops {
            let mut lp = Vec::new();
            for &(ec, orient) in uses {
                lp.extend(self.edge_use(b, ec, orient)?);
            }
            uv_loops.push((lp, *outer));
        }
        for pts in &poly_loops {
            let mut lp = Vec::new();
            let n = pts.len();
            for k in 0..n {
                let (p, q) = (pts[k], pts[(k + 1) % n]);
                lp.push(b.segment(p, q));
            }
            uv_loops.push((lp, false));
        }
        match b.add_face(shell, sid, &surf, sense, fid, uv_loops, &self.heals) {
            Err(e) if b.pole && poly_loops.is_empty() => {
                // A spherical face over a pole: plan how to split it, and build the solid
                // again with its edges cut where the pieces meet them.
                b.pole = false;
                let big = std::mem::take(&mut b.big);
                if let Some(plan) = self.plan_split(fid, &surf, sense, &loops) {
                    if big {
                        self.big_spheres.insert(fid);
                    }
                    let mut seen = Vec::new();
                    for (uses, _) in &loops {
                        for &(ec, _) in uses {
                            if seen.contains(&ec) {
                                continue;
                            }
                            seen.push(ec);
                            for (k, d) in plan.dirs.iter().enumerate() {
                                self.cuts.entry(ec).or_default().push(Cut { face: fid, k, o: plan.o, dir: *d, n: plan.c.cross(*d), wrap: [0, 1] });
                            }
                        }
                    }
                    self.plans.insert(fid, plan);
                    b.retry = true;
                } else if let Some(cut) = self.plan_seam(&surf, &loops) {
                    // Not over a pole: a band round the ball with no seam edge.
                    self.add_seam_plan(b, fid, cut, &loops);
                } else if let Some(axis) = self.plan_turn(&surf, &loops).filter(|_| !self.turns.contains_key(&fid)) {
                    // A band round the ball, seam and all, about another axis than the
                    // sphere's: the sphere set up about the band's axis.
                    self.turns.insert(fid, axis);
                    b.retry = true;
                }
                Err(e)
            }
            Err(e) if b.seamless && poly_loops.is_empty() => {
                // A face round a cylinder, cone, torus or periodic spline with no seam edge:
                // plan where the seam goes, and build the solid again with its two wrapping
                // boundaries cut there.
                b.seamless = false;
                if let Surface::Spline(ref sp) = surf
                    && (sp.closed_u ^ sp.closed_v)
                    && let Some((along_u, param, wrap)) = self.plan_spline_seam(sp, &loops)
                {
                    let cut = Cut { face: fid, k: 0, o: Vec3::ZERO, dir: Vec3::X, n: Vec3::Z, wrap };
                    self.spline_seams.insert(fid, (along_u, param, Arc::clone(sp)));
                    self.add_seam_plan(b, fid, cut, &loops);
                } else if let Some(cut) = self.plan_seam(&surf, &loops) {
                    self.add_seam_plan(b, fid, cut, &loops);
                } else if let Surface::Torus { frame, major, minor } = surf
                    && let Some((v_cut, wrap)) = self.plan_torus_v_seam(&surf, &loops)
                {
                    let _ = (frame, major, minor);
                    let cut = Cut { face: fid, k: 0, o: Vec3::ZERO, dir: Vec3::X, n: Vec3::Z, wrap };
                    self.torus_v_seams.insert(fid, v_cut);
                    self.add_seam_plan(b, fid, cut, &loops);
                } else if let Surface::Cone { .. } = surf
                    && let Some(wrap_li) = self.plan_cone_apex_seam(&surf, &loops)
                {
                    self.cone_apex_seams.insert(fid, wrap_li);
                    self.seams.insert(fid, Cut { face: fid, k: 0, o: Vec3::ZERO, dir: Vec3::X, n: Vec3::Z, wrap: [wrap_li, wrap_li] });
                    b.retry = true;
                } else if let Surface::Cylinder { .. } = surf
                    && let Some((w0, w1, v0, v1_opt, cut_opt)) = self.plan_cyl_bridge_seam(&surf, &loops)
                {
                    if let Some((ec1, cut)) = cut_opt {
                        self.cuts.entry(ec1).or_default().push(Cut { face: fid, k: 1, ..cut });
                    }
                    self.bridge_seams.insert(fid, (w0, w1, v0, v1_opt));
                    self.seams.insert(fid, Cut { face: fid, k: 0, o: Vec3::ZERO, dir: Vec3::X, n: Vec3::Z, wrap: [w0, w1] });
                    b.retry = true;
                }
                Err(e)
            }
            r => r.map(|_| None),
        }
    }

    /// The axis a band round a sphere goes round, when its boundaries (seams aside) are
    /// circles about one axis through the centre.
    fn plan_turn(&self, surf: &Surface, loops: &[(Vec<(u32, bool)>, bool)]) -> Option<Vec3> {
        let Surface::Sphere { frame, radius } = surf else { return None };
        let all: Vec<u32> = loops.iter().flat_map(|l| l.0.iter().map(|u| u.0)).collect();
        let mut axis: Option<Vec3> = None;
        for (uses, _) in loops {
            let mut pts = Vec::new();
            for &(ec, _) in uses {
                if all.iter().filter(|x| **x == ec).count() > 1 {
                    continue;
                }
                let (c, t0, t1, ..) = self.edge_geom(ec).ok()?;
                pts.extend((0..32).map(|k| c.eval(t0 + (t1 - t0) * k as f64 / 32.0) - frame.origin));
            }
            if pts.is_empty() {
                continue;
            }
            let mut area = Vec3::ZERO;
            for k in 0..pts.len() {
                area = area + pts[k].cross(pts[(k + 1) % pts.len()]);
            }
            let a = area.try_normalized().filter(|_| area.length() > 1e-9 * radius * radius)?;
            match axis {
                None => axis = Some(a),
                Some(x) if x.cross(a).length() < 1e-6 => {}
                _ => return None,
            }
        }
        axis
    }

    /// Cut the face's two wrapping boundaries where its seam goes, and build again.
    fn add_seam_plan(&mut self, b: &mut Builder, fid: u32, cut: Cut, loops: &[(Vec<(u32, bool)>, bool)]) {
        for (slot, &li) in cut.wrap.iter().enumerate() {
            for &(ec, _) in &loops[li].0 {
                self.cuts.entry(ec).or_default().push(Cut { face: fid, k: slot, ..cut });
            }
        }
        self.seams.insert(fid, Cut { face: fid, ..cut });
        b.retry = true;
    }

    /// Where a seam goes on a face round a cylinder, cone, sphere or torus that has none: a
    /// half-plane through the axis that meets two of the face's boundaries once each (inside
    /// an edge) and misses any other (hole) loops.
    fn plan_seam(&self, surf: &Surface, loops: &[(Vec<(u32, bool)>, bool)]) -> Option<Cut> {
        if loops.len() < 2 {
            return None;
        }
        let all: Vec<u32> = loops.iter().flat_map(|l| l.0.iter().map(|u| u.0)).collect();
        if all.iter().any(|e| all.iter().filter(|x| *x == e).count() > 1) {
            return None;
        }
        let geo: Vec<Vec<(Curve, f64, f64)>> = loops.iter().map(|(uses, _)| uses.iter().map(|&(ec, _)| self.edge_geom(ec).ok().map(|g| (g.0, g.1, g.2))).collect::<Option<Vec<_>>>()).collect::<Option<_>>()?;
        // The axes the boundaries may go round: the surface's own, and (a sphere has every
        // axis through its centre) the one the first boundary winds about.
        let (o, mut axes) = match surf {
            Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } | Surface::Torus { frame, .. } => (frame.origin, vec![frame.z]),
            Surface::Sphere { frame, .. } => (frame.origin, vec![frame.z]),
            _ => return None,
        };
        if matches!(surf, Surface::Sphere { .. }) {
            let mut area = Vec3::ZERO;
            let pts: Vec<Vec3> = geo[0].iter().flat_map(|(c, t0, t1)| (0..32).map(move |k| c.eval(t0 + (t1 - t0) * k as f64 / 32.0) - o)).collect();
            for k in 0..pts.len() {
                area = area + pts[k].cross(pts[(k + 1) % pts.len()]);
            }
            axes.extend(area.try_normalized());
        }
        let size = geo.iter().flatten().map(|(c, t0, _)| (c.eval(*t0) - o).length()).fold(1.0, f64::max);
        for axis in axes {
            if let Some(cut) = Self::seam_plane(&geo, o, axis, size) {
                return Some(cut);
            }
        }
        None
    }

    fn seam_plane(geo: &[Vec<(Curve, f64, f64)>], o: Vec3, axis: Vec3, size: f64) -> Option<Cut> {
        let e1 = axis.any_perpendicular();
        let e2 = axis.cross(e1);
        'turn: for k0 in 0..24 {
            let a = 0.17 + k0 as f64 * 0.261;
            let dir = e1 * a.dcos() + e2 * a.dsin();
            let n = axis.cross(dir);
            let mut hits = Vec::new();
            for (li, lp) in geo.iter().enumerate() {
                let mut count = 0;
                for (c, t0, t1) in lp {
                    for p in [c.eval(*t0), c.eval(*t1)] {
                        if (p - o).dot(n).abs() < 1e-6 * size && (p - o).dot(dir) > 0.0 {
                            continue 'turn;
                        }
                    }
                    count += crossings(c, *t0, *t1, o, dir, n).len();
                }
                if count == 1 {
                    hits.push(li);
                } else if count != 0 {
                    continue 'turn;
                }
            }
            if hits.len() == 2 {
                return Some(Cut { face: 0, k: 0, o, dir, n, wrap: [hits[0], hits[1]] });
            }
        }
        None
    }

    /// Where a seam goes on a periodic B-spline face (`closed_u ^ closed_v`) with no seam:
    /// a constant-`u` (or constant-`v`) isoparametric value that crosses exactly two loops
    /// once each (inside an edge) and misses any other loops.
    fn plan_spline_seam(&self, sp: &Arc<SplineSurface>, loops: &[(Vec<(u32, bool)>, bool)]) -> Option<(bool, f64, [usize; 2])> {
        if loops.len() < 2 {
            return None;
        }
        let all: Vec<u32> = loops.iter().flat_map(|l| l.0.iter().map(|u| u.0)).collect();
        if all.iter().any(|e| all.iter().filter(|x| *x == e).count() > 1) {
            return None;
        }
        let geo: Vec<Vec<(Curve, f64, f64)>> = loops.iter().map(|(uses, _)| uses.iter().map(|&(ec, _)| self.edge_geom(ec).ok().map(|g| (g.0, g.1, g.2))).collect::<Option<Vec<_>>>()).collect::<Option<_>>()?;
        let along_u = sp.closed_u;
        let (a0, a1) = if along_u { sp.domain_u() } else { sp.domain_v() };
        let period = a1 - a0;
        'try_u: for k0 in 0..24 {
            let val = a0 + period * (0.071 + k0 as f64 / 24.0).rem_euclid(1.0);
            let mut hits = Vec::new();
            for (li, lp) in geo.iter().enumerate() {
                let mut count = 0;
                for (c, t0, t1) in lp {
                    for p in [c.eval(*t0), c.eval(*t1)] {
                        let uv = sp.project(p);
                        let q = if along_u { uv.x } else { uv.y };
                        if wrap_diff(q, val, period).abs() < 1e-4 {
                            continue 'try_u;
                        }
                    }
                    count += spline_iso_crossings(c, *t0, *t1, sp, along_u, val, period).len();
                }
                if count == 1 {
                    hits.push(li);
                } else if count != 0 {
                    continue 'try_u;
                }
            }
            if hits.len() == 2 {
                return Some((along_u, val, [hits[0], hits[1]]));
            }
        }
        None
    }

    /// Where a constant-`v` (latitude circle) seam goes on a torus elbow whose loops wrap
    /// the tube (`v`) instead of the major axis (`u`).
    fn plan_torus_v_seam(&self, surf: &Surface, loops: &[(Vec<(u32, bool)>, bool)]) -> Option<(f64, [usize; 2])> {
        if loops.len() < 2 {
            return None;
        }
        let all: Vec<u32> = loops.iter().flat_map(|l| l.0.iter().map(|u| u.0)).collect();
        if all.iter().any(|e| all.iter().filter(|x| *x == e).count() > 1) {
            return None;
        }
        let geo: Vec<Vec<(Curve, f64, f64)>> = loops.iter().map(|(uses, _)| uses.iter().map(|&(ec, _)| self.edge_geom(ec).ok().map(|g| (g.0, g.1, g.2))).collect::<Option<Vec<_>>>()).collect::<Option<_>>()?;
        'try_v: for k0 in 0..24 {
            let v_cut = (0.17 + k0 as f64 * (TAU / 24.0)).rem_euclid(TAU);
            let mut hits = Vec::new();
            for (li, lp) in geo.iter().enumerate() {
                let mut count = 0;
                for (c, t0, t1) in lp {
                    for p in [c.eval(*t0), c.eval(*t1)] {
                        if wrap_diff(surf.project(p).y, v_cut, TAU).abs() < 1e-4 {
                            continue 'try_v;
                        }
                    }
                    count += surface_iso_crossings(c, *t0, *t1, surf, false, v_cut, TAU).len();
                }
                if count == 1 {
                    hits.push(li);
                } else if count != 0 {
                    continue 'try_v;
                }
            }
            if hits.len() == 2 {
                return Some((v_cut, [hits[0], hits[1]]));
            }
        }
        None
    }

    /// Find an unobstructed axial ruling connecting a vertex on one loop to either an aligned
    /// vertex on another loop or a single curve crossing on another loop (for helical threads
    /// or folded boundaries that defeat a full meridian cut).
    fn plan_cyl_bridge_seam(&self, surf: &Surface, loops: &[(Vec<(u32, bool)>, bool)]) -> Option<(usize, usize, u32, Option<u32>, Option<(u32, Cut)>)> {
        let Surface::Cylinder { frame, radius } = *surf else { return None };
        if loops.len() < 2 {
            return None;
        }
        let all: Vec<u32> = loops.iter().flat_map(|l| l.0.iter().map(|u| u.0)).collect();
        if all.iter().any(|e| all.iter().filter(|x| *x == e).count() > 1) {
            return None;
        }
        let geo: Vec<Vec<(u32, Curve, f64, f64)>> = loops.iter().map(|(uses, _)| uses.iter().map(|&(ec, _)| self.edge_geom(ec).ok().map(|g| (ec, g.0, g.1, g.2))).collect::<Option<Vec<_>>>()).collect::<Option<_>>()?;
        // Collect unique (loop_idx, step_vertex_root, angle, z) for every loop vertex.
        let mut verts: Vec<(usize, u32, f64, f64)> = Vec::new();
        for (li, (uses, _)) in loops.iter().enumerate() {
            for &(ec, _) in uses {
                let (_, _, _, _, (va, pa), (vz, pz)) = self.edge_geom(ec).ok()?;
                for (v, p) in [(self.root(va), pa), (self.root(vz), pz)] {
                    let rel = p - frame.origin;
                    let u = rel.dot(frame.y).datan2(rel.dot(frame.x));
                    let z = rel.dot(frame.z);
                    if !verts.iter().any(|&(l, rv, _, _)| l == li && rv == v) {
                        verts.push((li, v, u, z));
                    }
                }
            }
        }
        let blocked = |dir: Vec3, n: Vec3, z0: f64, z1: f64| {
            let (zlo, zhi) = if z0 < z1 { (z0, z1) } else { (z1, z0) };
            let eps = 1e-5 * (zhi - zlo).max(1e-3);
            geo.iter().flatten().any(|(_, c, t0, t1)| {
                crossings(c, *t0, *t1, frame.origin, dir, n).into_iter().any(|t| {
                    let z = (c.eval(t) - frame.origin).dot(frame.z);
                    z > zlo + eps && z < zhi - eps
                })
            })
        };
        let ang_tol = (1e-4 * radius.max(1.0) / radius.max(1e-6)).min(1e-3);
        // 1. Prefer an existing vertex-to-vertex bridge (no edge split needed).
        let mut best_vv: Option<(f64, usize, usize, u32, u32)> = None;
        for i in 0..verts.len() {
            let (l0, v0, u0, z0) = verts[i];
            for &(l1, v1, u1, z1) in &verts[i + 1..] {
                if l0 == l1 || wrap_diff(u1, u0, TAU).abs() > ang_tol {
                    continue;
                }
                let dz = (z1 - z0).abs();
                if dz < ploceus_geom::tol::LINEAR || best_vv.is_some_and(|b| dz >= b.0) {
                    continue;
                }
                let dir = frame.x * u0.dcos() + frame.y * u0.dsin();
                let n = frame.z.cross(dir);
                if !blocked(dir, n, z0, z1) {
                    best_vv = Some((dz, l0, l1, v0, v1));
                }
            }
        }
        if let Some((_, l0, l1, v0, v1)) = best_vv {
            return Some((l0, l1, v0, Some(v1), None));
        }
        // 2. Fallback: vertex-to-curve bridge cutting an edge of another loop once.
        let mut best_vc: Option<(f64, usize, usize, u32, u32, Cut)> = None;
        for &(l0, v0, u0, z0) in &verts {
            let dir = frame.x * u0.dcos() + frame.y * u0.dsin();
            let n = frame.z.cross(dir);
            for (l1, lp) in geo.iter().enumerate() {
                if l1 == l0 {
                    continue;
                }
                for (ec, c, t0, t1) in lp {
                    let ts = crossings(c, *t0, *t1, frame.origin, dir, n);
                    if ts.len() != 1 {
                        continue;
                    }
                    let z1 = (c.eval(ts[0]) - frame.origin).dot(frame.z);
                    let dz = (z1 - z0).abs();
                    if dz < ploceus_geom::tol::LINEAR || best_vc.is_some_and(|b| dz >= b.0) {
                        continue;
                    }
                    if !blocked(dir, n, z0, z1) {
                        let cut = Cut { face: 0, k: 1, o: frame.origin, dir, n, wrap: [l0, l1] };
                        best_vc = Some((dz, l0, l1, v0, *ec, cut));
                    }
                }
            }
        }
        best_vc.map(|(_, l0, l1, v0, ec1, cut)| (l0, l1, v0, None, Some((ec1, cut))))
    }

    /// Identify the single loop wrapping a cone's axis (for a cone face running to its apex
    /// with no seam edge, optionally with side hole loops).
    fn plan_cone_apex_seam(&self, surf: &Surface, loops: &[(Vec<(u32, bool)>, bool)]) -> Option<usize> {
        let Surface::Cone { frame, radius, half_angle } = *surf else { return None };
        if half_angle.abs() < 1e-12 || loops.is_empty() {
            return None;
        }
        let apex = frame.origin + frame.z * (-radius / half_angle.dtan());
        let geo: Vec<Vec<(Curve, f64, f64, bool)>> = loops.iter().map(|(uses, _)| {
            uses.iter().map(|&(ec, orient)| {
                let g = self.edge_geom(ec).ok()?;
                Some((g.0, g.1, g.2, orient == g.3))
            }).collect::<Option<Vec<_>>>()
        }).collect::<Option<_>>()?;
        let size = geo.iter().flatten().map(|(c, t0, _, _)| (c.eval(*t0) - apex).length()).fold(1.0, f64::max);
        let e1 = frame.z.any_perpendicular();
        let e2 = frame.z.cross(e1);
        let dir = e1;
        let n = e2;
        let mut wraps = Vec::new();
        for (li, lp) in geo.iter().enumerate() {
            // Winding angle around the cone axis across the oriented loop.
            let mut total = 0.0f64;
            for (c, t0, t1, fwd) in lp {
                let mut prev = {
                    let v = c.eval(*t0) - apex;
                    v.dot(n).datan2(v.dot(dir))
                };
                let mut dt = 0.0f64;
                for k in 1..=32 {
                    let t = t0 + (t1 - t0) * k as f64 / 32.0;
                    let v = c.eval(t) - apex;
                    let cur = v.dot(n).datan2(v.dot(dir));
                    dt += wrap_diff(cur, prev, TAU);
                    prev = cur;
                }
                total += if *fwd { dt } else { -dt };
            }
            if total.abs() > PI && lp.iter().any(|(c, t0, _, _)| (c.eval(*t0) - apex).length() > 1e-4 * size) {
                wraps.push(li);
            }
        }
        (wraps.len() == 1).then(|| wraps[0])
    }

    /// A face round a cylinder, cone, sphere, torus or periodic spline with no seam edge, built
    /// with a seam along its surface between its two wrapping boundaries (and any extra hole loops kept).
    #[allow(clippy::too_many_arguments)]
    fn seam_face(&mut self, b: &mut Builder, shell: ShellId, sid: SurfId, surf_in: &Surface, fid: u32, sense: bool, loops: &[(Vec<(u32, bool)>, bool)]) -> R<()> {
        let surf = surf_in;
        let fail = || KernelError::new(format!("face #{fid} goes round its {} with no seam edge, and Ploceus could not add one", surf.kind())).hint("split the face in the CAD program before exporting (a round face into two halves), or leave the part out");
        if let Some(&wrap_li) = self.cone_apex_seams.get(&fid)
            && let Surface::Cone { frame, radius, half_angle } = *surf
        {
            let mut lps = Vec::new();
            for (uses, _) in loops {
                let mut lp = Vec::new();
                for &(ec, orient) in uses {
                    lp.extend(self.edge_use(b, ec, orient)?);
                }
                lps.push(lp);
            }
            let start = |b: &Builder, (e, f): (EdgeId, bool)| {
                let ed = &b.body.edges[e.ix()];
                if f { ed.start } else { ed.end }
            };
            let v_base = start(b, lps[wrap_li][0]);
            let pa = b.body.vertices[v_base.ix()].point;
            let apex = frame.origin + frame.z * (-radius / half_angle.dtan());
            let v_apex = b.body.add_vertex(apex);
            let dir = (apex - pa).try_normalized().ok_or_else(fail)?;
            let seam = b.body.add_edge(Curve::Line { origin: pa, dir }, 0.0, pa.distance(apex), v_base, v_apex);
            let mut lp = lps[wrap_li].clone();
            lp.push((seam, true));
            lp.push((seam, false));
            let mut all_loops = vec![(lp, true)];
            for (li, hole) in lps.into_iter().enumerate() {
                if li != wrap_li {
                    all_loops.push((hole, false));
                }
            }
            b.add_face(shell, sid, surf, sense, fid, all_loops, &self.heals)?;
            b.seamless = false;
            self.heal(Kind::Seam, fid, 0.0);
            return Ok(());
        }
        let mut lps = Vec::new();
        for (uses, _) in loops {
            let mut lp = Vec::new();
            for &(ec, orient) in uses {
                lp.extend(self.edge_use(b, ec, orient)?);
            }
            lps.push(lp);
        }
        let start = |b: &Builder, (e, f): (EdgeId, bool)| {
            let ed = &b.body.edges[e.ix()];
            if f { ed.start } else { ed.end }
        };
        let (w0, w1, ends) = if let Some(&(bw0, bw1, v0_root, v1_opt)) = self.bridge_seams.get(&fid) {
            let x0 = *b.verts.get(&v0_root).ok_or_else(fail)?;
            let i0 = lps[bw0].iter().position(|c| start(b, *c) == x0).ok_or_else(fail)?;
            lps[bw0].rotate_left(i0);
            let x1 = match v1_opt {
                Some(v1_root) => *b.verts.get(&v1_root).ok_or_else(fail)?,
                None => *b.split_verts.get(&(fid, 1)).ok_or_else(fail)?,
            };
            let i1 = lps[bw1].iter().position(|c| start(b, *c) == x1).ok_or_else(fail)?;
            lps[bw1].rotate_left(i1);
            (bw0, bw1, vec![x0, x1])
        } else {
            let cut = self.seams[&fid];
            let [w0, w1] = cut.wrap;
            let mut ends = Vec::new();
            for (slot, &li) in [w0, w1].iter().enumerate() {
                let x = *b.split_verts.get(&(fid, slot)).ok_or_else(fail)?;
                let i = lps[li].iter().position(|c| start(b, *c) == x).ok_or_else(fail)?;
                lps[li].rotate_left(i);
                ends.push(x);
            }
            (w0, w1, ends)
        };
        let cut = self.seams[&fid];
        let (pa, pb) = (b.body.vertices[ends[0].ix()].point, b.body.vertices[ends[1].ix()].point);
        // Round a torus the two boundaries leave two faces to choose from, one each way round
        // (the outer and the inner half of a tube, both between the same circles): the file
        // says which by the way the boundary runs, the face on its left seen from outside.
        // +1 when the face goes on from the first boundary the way the other parameter grows.
        let onward = |b: &Builder, along_u: bool| -> f64 {
            let mut turn = 0.0;
            for &(e, fwd) in &lps[w0] {
                let ed = &b.body.edges[e.ix()];
                let at = |k: usize| {
                    let q = surf.project(ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 32.0));
                    if along_u { q.x } else { q.y }
                };
                let d: f64 = (0..32).map(|k| wrap_diff(at(k + 1), at(k), TAU)).sum();
                turn += if fwd { d } else { -d };
            }
            let left = if along_u { 1.0 } else { -1.0 };
            if (turn > 0.0) == sense { left } else { -left }
        };
        let (seam_curve, t0, t1, surf) = if let Some(&v_cut) = self.torus_v_seams.get(&fid)
            && let Surface::Torus { frame, major, minor } = *surf
        {
            // Latitude circle at constant v = v_cut between pa and pb.
            let r_lat = major + minor * v_cut.dcos();
            let h_lat = minor * v_cut.dsin();
            let c_lat = frame.origin + frame.z * h_lat;
            let ang = |p: Vec3| {
                let l = frame.dir_to_local(p - c_lat);
                l.y.datan2(l.x)
            };
            let (aa, ab) = (ang(pa), ang(pb));
            let mut du = (ab - aa).rem_euclid(TAU);
            let (z, t0, t1) = if onward(b, false) > 0.0 {
                (frame.z, aa, aa + du)
            } else {
                du = TAU - du;
                (-frame.z, -aa, -aa + du)
            };
            let cf = Frame::new(c_lat, z, frame.x);
            (Curve::Circle { frame: cf, radius: r_lat.abs() }, t0, t1, surf.clone())
        } else if let Some((along_u, val, sp)) = self.spline_seams.get(&fid).cloned() {
            let sc = spline_iso_curve(&sp, along_u, val);
            let uva = sp.project(pa);
            let uvb = sp.project(pb);
            let (ta, tb) = if along_u { (uva.y, uvb.y) } else { (uva.x, uvb.x) };
            let (c2, s0, s1) = if tb >= ta {
                (sc, ta, tb)
            } else {
                let (d0, d1) = sc.domain();
                (sc.reversed(), d0 + d1 - ta, d0 + d1 - tb)
            };
            (Curve::Spline(Arc::new(c2)), s0, s1, surf.clone())
        } else {
            match surf {
                // On a sphere: the meridian in the half-plane, the sphere set up about the axis
                // the band goes round (its poles in the holes, off the face).
                Surface::Sphere { frame, radius } => {
                    let axis = cut.dir.cross(cut.n);
                    let ang = |p: Vec3| ((p - frame.origin).dot(axis)).datan2((p - frame.origin).dot(cut.dir));
                    let (aa, ab) = (ang(pa), ang(pb));
                    let (z, t0, t1) = if ab > aa { (cut.dir.cross(axis), aa, ab) } else { (axis.cross(cut.dir), -aa, -ab) };
                    let c = Curve::Circle { frame: Frame::new(frame.origin, z, cut.dir), radius: *radius };
                    (c, t0, t1, Surface::Sphere { frame: Frame::new(frame.origin, axis, cut.dir), radius: *radius })
                }
                // On a torus: the meridian circle of radius minor in the half-plane.
                Surface::Torus { frame, major, minor } => {
                    let c_mer = frame.origin + cut.dir * *major;
                    let ang = |p: Vec3| ((p - c_mer).dot(frame.z)).datan2((p - c_mer).dot(cut.dir));
                    let (aa, ab) = (ang(pa), ang(pb));
                    let mut dv = (ab - aa).rem_euclid(TAU);
                    let (z, t0, t1) = if onward(b, true) > 0.0 {
                        (cut.dir.cross(frame.z), aa, aa + dv)
                    } else {
                        dv = TAU - dv;
                        (frame.z.cross(cut.dir), -aa, -aa + dv)
                    };
                    let c = Curve::Circle { frame: Frame::new(c_mer, z, cut.dir), radius: *minor };
                    (c, t0, t1, surf.clone())
                }
                _ => {
                    let dir = (pb - pa).try_normalized().ok_or_else(fail)?;
                    (Curve::Line { origin: pa, dir }, 0.0, pa.distance(pb), surf.clone())
                }
            }
        };
        let sid = if &surf == surf_in { sid } else { b.body.add_surface(surf.clone()) };
        let surf = &surf;
        let seam_gap = seam_curve.eval(t0).distance(pa).max(seam_curve.eval(t1).distance(pb));
        let seam = b.body.add_edge(seam_curve, t0, t1, ends[0], ends[1]);
        b.body.edges[seam.ix()].tol = ploceus_geom::tol::LINEAR.max(seam_gap * 1.5);
        if seam_gap > ploceus_geom::tol::LINEAR {
            self.heal(Kind::Tolerant, fid, seam_gap);
        }
        let mut lp = lps[w0].clone();
        lp.push((seam, true));
        lp.extend(lps[w1].iter().copied());
        lp.push((seam, false));
        let mut all_loops = vec![(lp, true)];
        for (li, hole) in lps.into_iter().enumerate() {
            if li != w0 && li != w1 {
                all_loops.push((hole, false));
            }
        }
        b.add_face(shell, sid, surf, sense, fid, all_loops, &self.heals)?;
        b.seamless = false;
        self.heal(Kind::Seam, fid, 0.0);
        Ok(())
    }

    /// The Ploceus edges a STEP edge use runs along, in the order the use runs.
    fn edge_use(&mut self, b: &mut Builder, ec: u32, orient: bool) -> R<Vec<(EdgeId, bool)>> {
        self.edge_use_d(b, ec, orient, 0)
    }

    fn edge_use_d(&mut self, b: &mut Builder, ec: u32, orient: bool, depth: u32) -> R<Vec<(EdgeId, bool)>> {
        if depth > MAX_DEPTH {
            return err(format!("edge #{ec} aliases itself in a cycle"));
        }
        // An edge written twice: the copy made first.
        if let Some(&(canon, same)) = self.ealias.get(&ec) {
            return self.edge_use_d(b, canon, orient == same, depth + 1);
        }
        let chain = self.edge(b, ec)?;
        Ok(if orient { chain } else { chain.into_iter().rev().map(|(e, f)| (e, !f)).collect() })
    }

    /// Where a spherical face over a pole is split: about the axis through the middle of the
    /// face (from the way its boundary winds), along four half-planes 90 degrees apart, turned
    /// so each meets the outer boundary once, inside an edge, and no hole. None when there is
    /// no such split.
    fn plan_split(&self, fid: u32, surf: &Surface, sense: bool, loops: &[(Vec<(u32, bool)>, bool)]) -> Option<Plan> {
        let Surface::Sphere { frame, radius: r } = *surf else { return None };
        let o = frame.origin;
        let _ = fid;
        // Seams (an edge used twice by the face) are not part of its boundary.
        let all: Vec<u32> = loops.iter().flat_map(|l| l.0.iter().map(|u| u.0)).collect();
        let mut geo: Vec<Vec<(Curve, f64, f64, bool)>> = Vec::new();
        for (uses, _) in loops {
            let mut lp = Vec::new();
            for &(ec, orient) in uses {
                if all.iter().filter(|x| **x == ec).count() > 1 {
                    continue;
                }
                let (c, t0, t1, same, _, _) = self.edge_geom(ec).ok()?;
                lp.push((c, t0, t1, orient == same));
            }
            if !lp.is_empty() {
                geo.push(lp);
            }
        }
        // The boundary's area vector: the face lies about it (or about its opposite, when
        // the face's normal points into the ball).
        let mut area = Vec3::ZERO;
        for lp in &geo {
            let mut pts = Vec::new();
            for (c, t0, t1, fwd) in lp {
                for k in 0..32 {
                    let f = k as f64 / 32.0;
                    let t = if *fwd { t0 + (t1 - t0) * f } else { t1 - (t1 - t0) * f };
                    pts.push(c.eval(t) - o);
                }
            }
            for k in 0..pts.len() {
                area = area + pts[k].cross(pts[(k + 1) % pts.len()]);
            }
        }
        let c = (if sense { area } else { -area }).try_normalized().filter(|_| area.length() > 1e-9 * r * r)?;
        let e1 = c.any_perpendicular();
        let e2 = c.cross(e1);
        'turn: for k0 in 0..12 {
            let phi0 = 0.13 + k0 as f64 * 0.127;
            let dirs: Vec<Vec3> = (0..4).map(|k| {
                let a = phi0 + k as f64 * PI / 2.0;
                e1 * a.dcos() + e2 * a.dsin()
            }).collect();
            let mut outer: Option<usize> = None;
            for (li, lp) in geo.iter().enumerate() {
                let mut counts = [0usize; 4];
                for (cv, t0, t1, _) in lp {
                    for (k, d) in dirs.iter().enumerate() {
                        let n = c.cross(*d);
                        // Not through a vertex.
                        for p in [cv.eval(*t0), cv.eval(*t1)] {
                            if ((p - o).dot(n)).abs() < 1e-6 * r.max(1.0) && (p - o).dot(*d) > 0.0 {
                                continue 'turn;
                            }
                        }
                        counts[k] += crossings(cv, *t0, *t1, o, *d, n).len();
                    }
                }
                if counts.iter().all(|n| *n == 1) && outer.is_none() {
                    outer = Some(li);
                } else if counts.iter().any(|n| *n > 0) {
                    continue 'turn;
                }
            }
            outer?;
            return Some(Plan { o, r, c, dirs });
        }
        None
    }

    /// A spherical face over a pole, built as pieces between the half-planes of its plan,
    /// meeting at a point in its middle: each piece is a sphere set up with its poles off it.
    fn split_face(&mut self, b: &mut Builder, shell: ShellId, fid: u32, sense: bool, loops: &[(Vec<(u32, bool)>, bool)]) -> R<()> {
        let plan = self.plans[&fid].clone();
        let all: Vec<u32> = loops.iter().flat_map(|l| l.0.iter().map(|u| u.0)).collect();
        let mut lps: Vec<Vec<(EdgeId, bool)>> = Vec::new();
        for (uses, _) in loops {
            let mut lp = Vec::new();
            for &(ec, orient) in uses {
                if all.iter().filter(|x| **x == ec).count() > 1 {
                    continue;
                }
                lp.extend(self.edge_use(b, ec, orient)?);
            }
            if !lp.is_empty() {
                lps.push(lp);
            }
        }
        let fail = || KernelError::new(format!("face #{fid} is a spherical face over a pole of its sphere that Ploceus could not split into pieces")).hint("split such faces in the CAD program before exporting (a ball into halves split across their flat sides, or smaller), or leave the part out");
        let n = plan.dirs.len();
        let cross_vs: Vec<VertexId> = (0..n).map(|k| b.split_verts.get(&(fid, k)).copied().ok_or_else(fail)).collect::<R<_>>()?;
        let end = |b: &Builder, (e, f): (EdgeId, bool)| {
            let ed = &b.body.edges[e.ix()];
            if f { ed.end } else { ed.start }
        };
        let oi = lps.iter().position(|lp| lp.iter().any(|c| cross_vs.contains(&end(b, *c)))).ok_or_else(fail)?;
        let outer = lps[oi].clone();
        // Where the outer loop meets each half-plane, in the loop's order.
        let marks: Vec<(usize, usize)> = outer.iter().enumerate().filter_map(|(i, c)| cross_vs.iter().position(|v| *v == end(b, *c)).map(|k| (i, k))).collect();
        if marks.len() != n {
            return Err(fail());
        }
        let centre = *b.centres.entry(fid).or_insert_with(|| b.body.add_vertex(plan.o + plan.c * plan.r));
        // The meridian from the centre to where half-plane k meets the boundary.
        let meridian = |b: &mut Builder, k: usize| -> EdgeId {
            if let Some(e) = b.meridians.get(&(fid, k)) {
                return *e;
            }
            let x = cross_vs[k];
            let q = (b.body.vertices[x.ix()].point - plan.o).normalized();
            let theta = q.dot(plan.c).clamp(-1.0, 1.0).dacos();
            let fr = Frame::new(plan.o, plan.c.cross(plan.dirs[k]), plan.c);
            let e = b.body.add_edge(Curve::Circle { frame: fr, radius: plan.r }, 0.0, theta, centre, x);
            let gap = b.body.vertices[x.ix()].point.distance(Curve::Circle { frame: fr, radius: plan.r }.eval(theta));
            b.body.edges[e.ix()].tol = ploceus_geom::tol::LINEAR.max(gap * 1.5);
            b.meridians.insert((fid, k), e);
            e
        };
        let holes: Vec<Vec<(EdgeId, bool)>> = lps.iter().enumerate().filter(|(i, _)| *i != oi).map(|(_, l)| l.clone()).collect();
        let mut used = vec![false; holes.len()];
        for m in 0..n {
            let (i, ki) = marks[m];
            let (j, kj) = marks[(m + 1) % n];
            // The boundary from the crossing at i to the crossing at j.
            let mut lp: Vec<(EdgeId, bool)> = Vec::new();
            let mut p = (i + 1) % outer.len();
            loop {
                lp.push(outer[p]);
                if p == j {
                    break;
                }
                p = (p + 1) % outer.len();
            }
            let mj = meridian(b, kj);
            let mi = meridian(b, ki);
            lp.push((mj, false));
            lp.push((mi, true));
            let (di, dj) = (plan.dirs[ki], plan.dirs[kj]);
            let bis = (di + dj).try_normalized().ok_or_else(fail)?;
            let wedge = di.dot(dj).clamp(-1.0, 1.0).dacos();
            let mut piece = vec![(lp, true)];
            for (h, hl) in holes.iter().enumerate() {
                let q = b.body.vertices[end(b, hl[0]).ix()].point - plan.o;
                let q = (q - plan.c * q.dot(plan.c)).try_normalized().ok_or_else(fail)?;
                let ang = |a: Vec3, c: Vec3| a.dot(c).clamp(-1.0, 1.0).dacos();
                if !used[h] && (ang(di, q) + ang(q, dj) - wedge).abs() < 1e-6 {
                    used[h] = true;
                    piece.push((hl.clone(), false));
                }
            }
            let surf = Surface::Sphere { frame: Frame::new(plan.o, plan.c.cross(bis), bis), radius: plan.r };
            let sid = b.body.add_surface(surf.clone());
            b.add_face(shell, sid, &surf, sense, fid, piece, &self.heals)?;
            b.pole = false;
        }
        if used.iter().any(|u| !u) {
            return Err(fail());
        }
        self.heal(Kind::PoleSplit, fid, n as f64);
        Ok(())
    }

    fn vertex_point(&self, vid: u32) -> R<Vec3> {
        let (_, va) = self.args(vid, &["VERTEX_POINT"])?;
        self.point(Self::refp(&va[1])?)
    }

    /// Re-orient `ORIENTED_EDGE` uses in a loop when an exporter flipped a direction flag so
    /// consecutive edges fail to meet end-to-start (using joined vertex roots).
    fn fix_loop_orient(&self, uses: &mut [(u32, bool)], fid: u32) {
        let n = uses.len();
        if n < 2 {
            return;
        }
        let ends = |ec: u32| -> Option<(u32, u32)> {
            let ec = self.ealias.get(&ec).map_or(ec, |x| x.0);
            let (_, ea) = self.args(ec, &["EDGE_CURVE"]).ok()?;
            Some((self.root(Self::refp(&ea[1]).ok()?), self.root(Self::refp(&ea[2]).ok()?)))
        };
        let ep: Vec<(u32, u32)> = match uses.iter().map(|&(ec, _)| ends(ec)).collect() {
            Some(v) => v,
            None => return,
        };
        let orient_ends = |i: usize, fwd: bool| if fwd { ep[i] } else { (ep[i].1, ep[i].0) };
        let ok = (0..n).all(|k| orient_ends(k, uses[k].1).1 == orient_ends((k + 1) % n, uses[(k + 1) % n].1).0);
        if ok {
            return;
        }
        // Try both starting orientations of edge 0 and greedily chain the rest.
        for start_fwd in [uses[0].1, !uses[0].1] {
            let mut trial = vec![start_fwd];
            let mut cur = orient_ends(0, start_fwd).1;
            let mut good = true;
            for k in 1..n {
                let (a, b) = ep[k];
                if a == cur {
                    trial.push(true);
                    cur = b;
                } else if b == cur {
                    trial.push(false);
                    cur = a;
                } else {
                    good = false;
                    break;
                }
            }
            if good && cur == orient_ends(0, start_fwd).0 {
                let mut flipped = 0usize;
                for (k, &f) in trial.iter().enumerate() {
                    if uses[k].1 != f {
                        uses[k].1 = f;
                        flipped += 1;
                    }
                }
                if flipped > 0 {
                    self.heal(Kind::EdgeFlip, fid, flipped as f64);
                }
                return;
            }
        }
    }

    /// A curve wrapped through `SURFACE_CURVE` / `SEAM_CURVE` / `TRIMMED_CURVE`, handling
    /// bounded segments of unbounded conics (`HYPERBOLA`, `PARABOLA`).
    fn curve_between(&self, id: u32, pa: Vec3, pz: Vec3) -> R<Curve> {
        self.curve_between_d(id, pa, pz, 0)
    }

    fn curve_between_d(&self, id: u32, pa: Vec3, pz: Vec3, depth: u32) -> R<Curve> {
        if depth > MAX_DEPTH {
            return err(format!("curve #{id} references itself in a cycle"));
        }
        let e = self.get(id)?;
        match e.name() {
            "SURFACE_CURVE" | "SEAM_CURVE" | "INTERSECTION_CURVE" | "BOUNDED_SURFACE_CURVE" | "TRIMMED_CURVE" => {
                let a = e.parts[0].1.as_slice();
                self.curve_between_d(Self::refp(&a[1])?, pa, pz, depth + 1)
            }
            "HYPERBOLA" => {
                let a = e.parts[0].1.as_slice();
                let f = self.axis(Self::refp(&a[1])?)?;
                let (ra, rb) = (Self::num(&a[2])? * self.len, Self::num(&a[3])? * self.len);
                let (la, lz) = (f.to_local(pa), f.to_local(pz));
                let dasinh = |y: f64| {
                    let a = y.abs();
                    let v = (a + (a * a + 1.0).sqrt()).dln();
                    if y < 0.0 { -v } else { v }
                };
                let dcosh = |t: f64| {
                    let s = t.dsinh();
                    (1.0 + s * s).sqrt()
                };
                let (t0, t1) = (dasinh(la.y / rb), dasinh(lz.y / rb));
                let (tm, dt) = (0.5 * (t0 + t1), 0.5 * (t1 - t0));
                let w1 = dcosh(dt);
                let p0 = f.to_world(v3(ra * dcosh(t0), rb * t0.dsinh(), 0.0));
                let p1 = f.to_world(v3(ra * dcosh(tm) / w1, rb * tm.dsinh() / w1, 0.0));
                let p2 = f.to_world(v3(ra * dcosh(t1), rb * t1.dsinh(), 0.0));
                Ok(Curve::Spline(Arc::new(SplineCurve::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], vec![p0, p1, p2], vec![1.0, w1, 1.0], false, 0.0))))
            }
            "PARABOLA" => {
                let a = e.parts[0].1.as_slice();
                let f = self.axis(Self::refp(&a[1])?)?;
                let fd = Self::num(&a[2])? * self.len;
                let (la, lz) = (f.to_local(pa), f.to_local(pz));
                let (t0, t1) = (la.y, lz.y);
                let p0 = f.to_world(v3(t0 * t0 / (4.0 * fd), t0, 0.0));
                let p1 = f.to_world(v3(t0 * t1 / (4.0 * fd), 0.5 * (t0 + t1), 0.0));
                let p2 = f.to_world(v3(t1 * t1 / (4.0 * fd), t1, 0.0));
                Ok(Curve::Spline(Arc::new(SplineCurve::new(2, vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0], vec![p0, p1, p2], Vec::new(), false, 0.0))))
            }
            _ => self.curve(id),
        }
    }

    /// An edge's curve, run from the start to the end vertex: (curve, t0, t1, whether it
    /// runs the way the STEP edge does, its start and end vertices with their points).
    #[allow(clippy::type_complexity)]
    fn edge_geom(&self, ec: u32) -> R<(Curve, f64, f64, bool, (u32, Vec3), (u32, Vec3))> {
        let (_, ea) = self.args(ec, &["EDGE_CURVE"])?;
        let (v1, v2) = (Self::refp(&ea[1])?, Self::refp(&ea[2])?);
        let same = Self::logical(&ea[4]);
        let (p1, p2) = (self.vertex_point(v1)?, self.vertex_point(v2)?);
        let (a, z) = if same { (v1, v2) } else { (v2, v1) };
        let (pa, pz) = if same { (p1, p2) } else { (p2, p1) };
        let curve = self.curve_between(Self::refp(&ea[3])?, pa, pz)?;
        let closed = a == z;
        let (curve, t0, t1) = params(curve, pa, pz, closed).ok_or_else(|| KernelError::new(format!("edge #{ec} does not run along its curve from one vertex to the other")))?;
        Ok((curve, t0, t1, same, (a, pa), (z, pz)))
    }

    /// An edge (made once per STEP edge), as the Ploceus edges it runs along from its first
    /// vertex to its second (more than one where a split face cuts it), each with whether it
    /// runs that way.
    fn edge(&mut self, b: &mut Builder, ec: u32) -> R<Vec<(EdgeId, bool)>> {
        if let Some(x) = b.edges.get(&ec) {
            return Ok(x.clone());
        }
        let (curve, t0, t1, same, (a, pa), (z, pz)) = self.edge_geom(ec)?;
        let (ra, rz) = (self.root(a), self.root(z));
        let va = b.vertex(ra, if ra == a { pa } else { self.vertex_point(ra)? });
        let vz = b.vertex(rz, if rz == z { pz } else { self.vertex_point(rz)? });
        // How far the curve's ends are from its vertices (as joined).
        let (qa, qz) = (b.body.vertices[va.ix()].point, b.body.vertices[vz.ix()].point);
        let gap = curve.eval(t0).distance(pa).max(curve.eval(t1).distance(pz)).max(curve.eval(t0).distance(qa)).max(curve.eval(t1).distance(qz));
        let max_gap = self.max_edge_gap(&curve, t0, t1);
        if gap > max_gap {
            let at = if curve.eval(t0).distance(pa).max(curve.eval(t0).distance(qa)) >= curve.eval(t1).distance(pz).max(curve.eval(t1).distance(qz)) { a } else { z };
            return Err(KernelError::new(format!("edge #{ec} in the STEP file ends {gap:.3} mm from its vertex #{at}: more than the {max_gap:.3} mm gap the reader mends"))
                .hint("the file's edges do not meet at their corners; repair the part in its CAD program (or export it again with a finer tolerance)"));
        }
        if gap > ploceus_geom::tol::LINEAR {
            self.heal(Kind::Tolerant, ec, gap);
        }
        // Where the pieces of a split face meet this edge.
        let mut splits: Vec<(f64, (u32, usize))> = Vec::new();
        for cut in self.cuts.get(&ec).into_iter().flatten() {
            let ts = if let Some((along_u, val, sp)) = self.spline_seams.get(&cut.face) {
                let (a0, a1) = if *along_u { sp.domain_u() } else { sp.domain_v() };
                spline_iso_crossings(&curve, t0, t1, sp, *along_u, *val, a1 - a0)
            } else if let Some(&v_cut) = self.torus_v_seams.get(&cut.face) {
                // Find the torus surface from the face entity (stored in self.e).
                let surf = self.args(cut.face, &["ADVANCED_FACE", "FACE_SURFACE", "FACE"])
                    .ok()
                    .and_then(|(_, fa)| fa.get(2).and_then(|p| Self::refp(p).ok()))
                    .and_then(|sid| self.surface_new(sid, &[]).ok());
                match surf {
                    Some(s) => surface_iso_crossings(&curve, t0, t1, &s, false, v_cut, TAU),
                    None => Vec::new(),
                }
            } else {
                crossings(&curve, t0, t1, cut.o, cut.dir, cut.n)
            };
            for t in ts {
                splits.push((t, (cut.face, cut.k)));
            }
        }
        splits.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut chain = Vec::new();
        {
            let mut ts = vec![t0];
            let mut vs = vec![va];
            // Where a cut meets a vertex that is there already (two round faces next to each
            // other, their seams set at the same angle): that vertex, not a second one with an
            // edge of no length between them.
            let same_place = |s: f64, t: f64| {
                let p = curve.eval(t);
                p.distance(curve.eval(s)) <= ploceus_geom::tol::LINEAR && p.distance(curve.eval(0.5 * (s + t))) <= ploceus_geom::tol::LINEAR
            };
            for (t, key) in &splits {
                let near = if same_place(*ts.last().unwrap(), *t) {
                    vs.last().copied()
                } else if same_place(t1, *t) {
                    Some(vz)
                } else {
                    None
                };
                if let Some(v) = near {
                    b.split_verts.insert(*key, v);
                    continue;
                }
                let v = b.body.add_vertex(curve.eval(*t));
                b.split_verts.insert(*key, v);
                ts.push(*t);
                vs.push(v);
            }
            ts.push(t1);
            vs.push(vz);
            for k in 0..ts.len() - 1 {
                let e = b.body.add_edge(curve.clone(), ts[k], ts[k + 1], vs[k], vs[k + 1]);
                b.body.edges[e.ix()].tol = ploceus_geom::tol::LINEAR.max(gap * 1.5);
                chain.push((e, true));
            }
        }
        for v in [va, vz] {
            let vt = &mut b.body.vertices[v.ix()].tol;
            *vt = vt.max(gap * 1.5);
        }
        // In the STEP edge's own direction.
        let chain: Vec<(EdgeId, bool)> = if same { chain } else { chain.into_iter().rev().map(|(e, f)| (e, !f)).collect() };
        b.edges.insert(ec, chain.clone());
        Ok(chain)
    }
}

/// Recognize a flat B-spline surface whose control points all lie on one plane within
/// 1e-8 mm, keeping the spline's natural normal direction (so `OFFSET_SURFACE` stays exact).
fn recognize_plane(sp: &SplineSurface) -> Option<Surface> {
    let ctrl = &sp.ctrl;
    if ctrl.len() < 3 {
        return None;
    }
    let o = ctrl[0];
    let p1 = ctrl.iter().copied().max_by(|a, b| a.distance(o).total_cmp(&b.distance(o)))?;
    let v1 = p1 - o;
    if v1.length() < 1e-9 {
        return None;
    }
    let x = v1 / v1.length();
    let (p2, max_d) = ctrl.iter().copied().map(|p| {
        let d = (p - o) - x * (p - o).dot(x);
        (p, d.length())
    }).max_by(|a, b| a.1.total_cmp(&b.1))?;
    if max_d < 1e-9 {
        return None;
    }
    let mut n = x.cross(p2 - o).try_normalized()?;
    if !ctrl.iter().all(|p| (*p - o).dot(n).abs() < 1e-8) {
        return None;
    }
    // Preserve the spline's natural normal (Su x Sv) at the domain midpoint.
    let ((u0, u1), (v0, v1_)) = (sp.domain_u(), sp.domain_v());
    let dd = sp.derivs(0.5 * (u0 + u1), 0.5 * (v0 + v1_));
    let nat = dd[1][0].cross(dd[0][1]);
    if nat.length() > 1e-9 && n.dot(nat) < 0.0 {
        n = -n;
    }
    Some(Surface::Plane { frame: Frame::new(o, n, x) })
}

/// How far `p` is from the part of a curve over [t0, t1] (infinite when its nearest point
/// on the whole curve is outside the range: two half circles share a circle, not a range).
fn on_edge(c: &Curve, t0: f64, t1: f64, p: Vec3) -> f64 {
    let mut t = c.project(p);
    if c.is_periodic() {
        while t < t0 - 1e-9 {
            t += TAU;
        }
        while t > t0 + TAU {
            t -= TAU;
        }
    }
    if t >= t0 - 1e-9 && t <= t1 + 1e-9 { c.eval(t).distance(p) } else { f64::INFINITY }
}

/// Signed shortest wrapped difference `(a - b)` in `[-period/2, period/2]`.
fn wrap_diff(a: f64, b: f64, period: f64) -> f64 {
    let mut d = (a - b).rem_euclid(period);
    if d > 0.5 * period {
        d -= period;
    }
    d
}

/// Where a curve over `[t0, t1]` crosses a constant isoparametric line on a periodic surface.
fn surface_iso_crossings(c: &Curve, t0: f64, t1: f64, surf: &Surface, along_u: bool, val: f64, period: f64) -> Vec<f64> {
    let m = 128;
    let g = |t: f64| {
        let uv = surf.project(c.eval(t));
        wrap_diff(if along_u { uv.x } else { uv.y }, val, period)
    };
    let mut out = Vec::new();
    let mut prev = (t0, g(t0));
    for k in 1..=m {
        let t = t0 + (t1 - t0) * k as f64 / m as f64;
        let cur = (t, g(t));
        if (prev.1 < 0.0) != (cur.1 < 0.0) && (cur.1 - prev.1).abs() < 0.25 * period && prev.1 != 0.0 && cur.1 != 0.0 {
            let (mut lo, mut hi) = (prev.0, cur.0);
            let neg_lo = prev.1 < 0.0;
            for _ in 0..80 {
                let mid = 0.5 * (lo + hi);
                if (g(mid) < 0.0) == neg_lo {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let t = 0.5 * (lo + hi);
            if t > t0 + 1e-9 && t < t1 - 1e-9 {
                out.push(t);
            }
        }
        prev = cur;
    }
    out
}

/// Where a curve over `[t0, t1]` crosses a constant isoparametric line on a periodic B-spline surface.
fn spline_iso_crossings(c: &Curve, t0: f64, t1: f64, sp: &SplineSurface, along_u: bool, val: f64, period: f64) -> Vec<f64> {
    let m = 128;
    let g = |t: f64| {
        let uv = sp.project(c.eval(t));
        wrap_diff(if along_u { uv.x } else { uv.y }, val, period)
    };
    let mut out = Vec::new();
    let mut prev = (t0, g(t0));
    for k in 1..=m {
        let t = t0 + (t1 - t0) * k as f64 / m as f64;
        let cur = (t, g(t));
        // Ignore the opposite wrap-around jump of size ~period/2.
        if (prev.1 < 0.0) != (cur.1 < 0.0) && (cur.1 - prev.1).abs() < 0.25 * period && prev.1 != 0.0 && cur.1 != 0.0 {
            let (mut lo, mut hi) = (prev.0, cur.0);
            let neg_lo = prev.1 < 0.0;
            for _ in 0..80 {
                let mid = 0.5 * (lo + hi);
                if (g(mid) < 0.0) == neg_lo {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let t = 0.5 * (lo + hi);
            if t > t0 + 1e-9 && t < t1 - 1e-9 {
                out.push(t);
            }
        }
        prev = cur;
    }
    out
}

/// Exact isoparametric `SplineCurve` extracted from a `SplineSurface` at constant `u` (or `v`).
fn spline_iso_curve(sp: &SplineSurface, along_u: bool, val: f64) -> SplineCurve {
    let rational = !sp.weights.is_empty();
    let (p, knots, n) = if along_u { (sp.du, &sp.ku, sp.nu) } else { (sp.dv, &sp.kv, sp.nv) };
    let span = ploceus_geom::nurbs::find_span(p, knots, n, val);
    let b = ploceus_geom::nurbs::ders_basis(span, val, p, 0, knots)[0];
    let out_n = if along_u { sp.nv } else { sp.nu };
    let mut ctrl = Vec::with_capacity(out_n);
    let mut weights = if rational { Vec::with_capacity(out_n) } else { Vec::new() };
    for j in 0..out_n {
        let mut h = [0.0f64; 4];
        for r in 0..=p {
            let idx = span - p + r;
            let (pt, w) = if along_u {
                let k = idx * sp.nv + j;
                (sp.ctrl[k], if rational { sp.weights[k] } else { 1.0 })
            } else {
                let k = j * sp.nv + idx;
                (sp.ctrl[k], if rational { sp.weights[k] } else { 1.0 })
            };
            let br = b[r];
            h[0] += br * pt.x * w;
            h[1] += br * pt.y * w;
            h[2] += br * pt.z * w;
            h[3] += br * w;
        }
        ctrl.push(v3(h[0] / h[3], h[1] / h[3], h[2] / h[3]));
        if rational {
            weights.push(h[3]);
        }
    }
    if along_u {
        SplineCurve::new(sp.dv, sp.kv.clone(), ctrl, weights, sp.closed_v, sp.tol)
    } else {
        SplineCurve::new(sp.du, sp.ku.clone(), ctrl, weights, sp.closed_u, sp.tol)
    }
}

/// Where a curve over [t0, t1] crosses the half-plane through `o` spanned by the unit
/// directions `dir` and (normal) `n`: the parameters, inside the range.
fn crossings(c: &Curve, t0: f64, t1: f64, o: Vec3, dir: Vec3, n: Vec3) -> Vec<f64> {
    let m = 128;
    let g = |t: f64| (c.eval(t) - o).dot(n);
    let mut out = Vec::new();
    let mut prev = (t0, g(t0));
    for k in 1..=m {
        let t = t0 + (t1 - t0) * k as f64 / m as f64;
        let cur = (t, g(t));
        if (prev.1 < 0.0) != (cur.1 < 0.0) && prev.1 != 0.0 && cur.1 != 0.0 {
            let (mut lo, mut hi) = (prev.0, cur.0);
            let neg_lo = prev.1 < 0.0;
            for _ in 0..80 {
                let mid = 0.5 * (lo + hi);
                if (g(mid) < 0.0) == neg_lo {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            let t = 0.5 * (lo + hi);
            if (c.eval(t) - o).dot(dir) > 0.0 && t > t0 + 1e-9 && t < t1 - 1e-9 {
                out.push(t);
            }
        }
        prev = cur;
    }
    out
}

/// A curve parameterised from `pa` to `pz` (the same point for a closed edge): the curve,
/// turned round if it runs the other way, and its range.
fn params(curve: Curve, pa: Vec3, pz: Vec3, closed: bool) -> Option<(Curve, f64, f64)> {
    match curve {
        Curve::Line { origin, dir } => {
            let (t0, t1) = ((pa - origin).dot(dir), (pz - origin).dot(dir));
            if t1 > t0 + 1e-12 {
                Some((Curve::Line { origin, dir }, t0, t1))
            } else if t0 > t1 + 1e-12 {
                Some((Curve::Line { origin, dir: -dir }, -t0, -t1))
            } else {
                None
            }
        }
        Curve::Circle { frame, radius } => {
            let ang = |p: Vec3| {
                let l = frame.to_local(p);
                l.y.datan2(l.x).rem_euclid(TAU)
            };
            let t0 = ang(pa);
            let mut t1 = ang(pz);
            if closed {
                t1 = t0 + TAU;
            } else if t1 <= t0 + 1e-12 {
                t1 += TAU;
            }
            Some((Curve::Circle { frame, radius }, t0, t1))
        }
        Curve::Spline(s) => {
            let (a, z) = s.domain();
            if closed {
                if s.closed {
                    let t0 = s.project(pa);
                    return Some((Curve::Spline(s), t0, t0 + TAU));
                }
                return Some((Curve::Spline(s), a, z));
            }
            let near = |p: Vec3, t: f64| s.eval(t).distance(p) < 1e-6;
            let mut t0 = if near(pa, a) { a } else if near(pa, z) && !s.closed { z } else { s.project(pa) };
            let mut t1 = if near(pz, z) { z } else if near(pz, a) && !s.closed { a } else { s.project(pz) };
            if s.closed {
                if t1 <= t0 + 1e-12 {
                    t1 += TAU;
                }
                return Some((Curve::Spline(s), t0, t1));
            }
            if t1 > t0 + 1e-12 {
                return Some((Curve::Spline(s), t0, t1));
            }
            // It runs the other way: turn it round.
            let r = Arc::new(s.reversed());
            let (ra, rz) = r.domain();
            t0 = ra + rz - t0;
            t1 = ra + rz - t1;
            (t1 > t0 + 1e-12).then_some((Curve::Spline(r), t0, t1))
        }
        Curve::Section(_) => None,
    }
}

/// Knots from STEP's distinct values and multiplicities.
fn expand(mults: &[P], knots: &[P]) -> R<Vec<f64>> {
    if mults.len() != knots.len() {
        return err("a B-spline's knot multiplicities do not match its knots");
    }
    let mut out = Vec::new();
    for (m, k) in mults.iter().zip(knots) {
        let m = Reader::num(m)? as usize;
        let k = Reader::num(k)?;
        if m > 64 {
            return err(format!("a B-spline's knot is given {m} times over: more than its degree allows"));
        }
        out.extend(std::iter::repeat_n(k, m));
    }
    Ok(out)
}

/// Insert knot `u` once into a homogeneous control polygon (Boehm).
fn insert(p: usize, knots: &mut Vec<f64>, pw: &mut Vec<[f64; 4]>, u: f64) {
    let n = pw.len();
    // The span: the last knot at or below u.
    let k = knots.iter().rposition(|x| *x <= u).unwrap_or(p).min(knots.len() - 2).max(p);
    let mut q = Vec::with_capacity(n + 1);
    for i in 0..=n {
        if i + p <= k {
            q.push(pw[i]);
        } else if i > k {
            q.push(pw[i - 1]);
        } else {
            let den = knots[i + p] - knots[i];
            let a = if den.abs() < 1e-300 { 0.0 } else { (u - knots[i]) / den };
            if a == 0.0 || i >= n {
                q.push(pw[i - 1]);
            } else {
                let (x, y) = (pw[i], pw[i - 1]);
                q.push([a * x[0] + (1.0 - a) * y[0], a * x[1] + (1.0 - a) * y[1], a * x[2] + (1.0 - a) * y[2], a * x[3] + (1.0 - a) * y[3]]);
            }
        }
    }
    knots.insert(k + 1, u);
    *pw = q;
}

/// Clamp a curve's ends (an unclamped or periodic knot vector), keeping its shape over its
/// domain: the ends' knots raised to multiplicity p + 1 by insertion, outer poles dropped.
fn clamp(p: usize, knots: Vec<f64>, ctrl: Vec<Vec3>, w: Vec<f64>) -> (Vec<f64>, Vec<Vec3>, Vec<f64>) {
    let n = ctrl.len();
    let (a, z) = (knots[p], knots[n]);
    let clamped = knots[..=p].iter().all(|k| *k == a) && knots[n..].iter().all(|k| *k == z);
    if clamped {
        return (knots, ctrl, w);
    }
    let mut pw: Vec<[f64; 4]> = ctrl.iter().enumerate().map(|(i, c)| {
        let wi = if w.is_empty() { 1.0 } else { w[i] };
        [c.x * wi, c.y * wi, c.z * wi, wi]
    }).collect();
    let mut k = knots;
    for u in [a, z] {
        while k.iter().filter(|x| **x == u).count() < p {
            insert(p, &mut k, &mut pw, u);
        }
    }
    // At a knot of multiplicity p in places r..r+p-1 the curve is at pole r - 1: keep the
    // poles from the start's to the end's.
    let last_a = k.iter().rposition(|x| *x == a).unwrap();
    let first_z = k.iter().position(|x| *x == z).unwrap();
    let pw: Vec<[f64; 4]> = pw[last_a - p..first_z].to_vec();
    let mut nk = vec![a; p + 1];
    nk.extend(k.iter().filter(|x| **x > a && **x < z));
    nk.extend(std::iter::repeat_n(z, p + 1));
    let rational = !w.is_empty();
    let ctrl: Vec<Vec3> = pw.iter().map(|q| v3(q[0] / q[3], q[1] / q[3], q[2] / q[3])).collect();
    let w: Vec<f64> = if rational { pw.iter().map(|q| q[3]).collect() } else { Vec::new() };
    debug_assert_eq!(nk.len(), ctrl.len() + p + 1);
    (nk, ctrl, w)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn clamp_surface(du: usize, dv: usize, ku: Vec<f64>, kv: Vec<f64>, nu: usize, nv: usize, ctrl: Vec<Vec3>, w: Vec<f64>) -> (Vec<f64>, Vec<f64>, usize, usize, Vec<Vec3>, Vec<f64>) {
    let is_clamped = |k: &[f64], p: usize, n: usize| k[..=p].iter().all(|x| *x == k[p]) && k[n..].iter().all(|x| *x == k[n]);
    if is_clamped(&ku, du, nu) && is_clamped(&kv, dv, nv) {
        return (ku, kv, nu, nv, ctrl, w);
    }
    let wt = |i: usize| if w.is_empty() { 1.0 } else { w[i] };
    // Clamp each row along v, then each column along u.
    let mut rows: Vec<(Vec<f64>, Vec<Vec3>, Vec<f64>)> = Vec::new();
    for i in 0..nu {
        let c: Vec<Vec3> = (0..nv).map(|j| ctrl[i * nv + j]).collect();
        let ww: Vec<f64> = (0..nv).map(|j| wt(i * nv + j)).collect();
        rows.push(clamp(dv, kv.clone(), c, ww));
    }
    let kv2 = rows[0].0.clone();
    let nv2 = rows[0].1.len();
    let mut cols: Vec<(Vec<f64>, Vec<Vec3>, Vec<f64>)> = Vec::new();
    for j in 0..nv2 {
        let c: Vec<Vec3> = rows.iter().map(|r| r.1[j]).collect();
        let ww: Vec<f64> = rows.iter().map(|r| r.2[j]).collect();
        cols.push(clamp(du, ku.clone(), c, ww));
    }
    let ku2 = cols[0].0.clone();
    let nu2 = cols[0].1.len();
    let mut c2 = Vec::with_capacity(nu2 * nv2);
    let mut w2 = Vec::with_capacity(nu2 * nv2);
    for i in 0..nu2 {
        for col in cols.iter() {
            c2.push(col.1[i]);
            w2.push(col.2[i]);
        }
    }
    let w2 = if w.is_empty() && w2.iter().all(|x| (*x - 1.0).abs() < 1e-15) { Vec::new() } else { w2 };
    (ku2, kv2, nu2, nv2, c2, w2)
}

// ---------------------------------------------------------------------------------------
// Building one solid

/// How far apart two vertices of a file may be and still be joined as one (mm).
const VERTEX_GAP: f64 = 1e-3;

#[derive(Default)]
struct Builder {
    body: Body,
    /// Shells that are separate pieces of one shell of the file: (the shell, the one it was in).
    pieces: Vec<(usize, usize)>,
    /// Surfaces of the solid touch along edges they share.
    touching: bool,
    verts: HashMap<u32, VertexId>,
    /// Each STEP edge as the Ploceus edges it runs along, from its first vertex to its second.
    edges: HashMap<u32, Vec<(EdgeId, bool)>>,
    surfs: HashMap<u32, SurfId>,
    /// Straight edges of poly loops, by their end points.
    segs: Vec<(Vec3, Vec3, EdgeId)>,
    seg_verts: Vec<(Vec3, VertexId)>,
    /// The STEP face each face came from.
    face_ids: Vec<u32>,
    /// A face just refused covers a pole of its sphere; build again (a split is planned).
    pole: bool,
    /// A face just refused goes round a cylinder or cone with no seam edge.
    seamless: bool,
    /// Spherical faces to turn over when every boundary is wound against them (read as
    /// written they made the solid pass through itself).
    turned_spheres: Vec<u32>,
    /// A face just refused is a spherical face wound against its boundary.
    big: bool,
    retry: bool,
    /// Split spherical faces: where each half-plane meets the boundary, the middle point,
    /// and the meridian edges from it.
    split_verts: HashMap<(u32, usize), VertexId>,
    centres: HashMap<u32, VertexId>,
    meridians: HashMap<(u32, usize), EdgeId>,
    /// Faces with an edge off them by more than the kernel's tolerance, and by how much.
    tolerant: Vec<(u32, f64)>,
    /// Maximum curve-to-surface deviation accepted when chaining pcurves (mm).
    max_face_dev: f64,
}

impl Builder {
    fn vertex(&mut self, id: u32, p: Vec3) -> VertexId {
        if let Some(&v) = self.verts.get(&id) {
            return v;
        }
        let v = self.body.add_vertex(p);
        self.verts.insert(id, v);
        v
    }

    /// A straight edge of a faceted solid, shared by the two faces either side.
    fn segment(&mut self, p: Vec3, q: Vec3) -> (EdgeId, bool) {
        for &(a, c, e) in &self.segs {
            if a.distance(p) < 1e-9 && c.distance(q) < 1e-9 {
                return (e, true);
            }
            if a.distance(q) < 1e-9 && c.distance(p) < 1e-9 {
                return (e, false);
            }
        }
        let mut vert = |x: Vec3, b: &mut Body| match self.seg_verts.iter().find(|(y, _)| y.distance(x) < 1e-9) {
            Some(&(_, v)) => v,
            None => {
                let v = b.add_vertex(x);
                self.seg_verts.push((x, v));
                v
            }
        };
        let (vp, vq) = (vert(p, &mut self.body), vert(q, &mut self.body));
        let e = self.body.add_edge(Curve::line_through(p, q), 0.0, p.distance(q), vp, vq);
        self.segs.push((p, q, e));
        (e, true)
    }

    /// Add a face: pcurves for each loop, chained so periodic branches agree, the outer
    /// loop first.
    #[allow(clippy::too_many_arguments)]
    fn add_face(&mut self, shell: ShellId, sid: SurfId, surf: &Surface, mut sense: bool, fid: u32, mut loops: Vec<(Vec<(EdgeId, bool)>, bool)>, heals: &RefCell<Heals>) -> R<()> {
        // Two loops through the same vertex are one loop that touches itself there (STEP
        // writers split such a loop): join them back at that vertex.
        let ends = |b: &Body, (e, f): (EdgeId, bool)| {
            let ed = &b.edges[e.ix()];
            if f { (ed.start, ed.end) } else { (ed.end, ed.start) }
        };
        'join: loop {
            for i in 0..loops.len() {
                for j in i + 1..loops.len() {
                    let vi: Vec<VertexId> = loops[i].0.iter().map(|c| ends(&self.body, *c).1).collect();
                    let Some((ka, kb)) = loops[j].0.iter().enumerate().find_map(|(kb, c)| vi.iter().position(|v| *v == ends(&self.body, *c).0).map(|ka| (ka, kb))) else { continue };
                    // Loop i rotated to end at the vertex, then loop j from it.
                    let (a, b) = (&loops[i].0, &loops[j].0);
                    let mut joined: Vec<(EdgeId, bool)> = a[ka + 1..].iter().chain(&a[..=ka]).copied().collect();
                    joined.extend(b[kb..].iter().chain(&b[..kb]).copied());
                    let outer = loops[i].1 || loops[j].1;
                    loops.remove(j);
                    loops[i] = (joined, outer);
                    continue 'join;
                }
            }
            break;
        }
        let (surf, sid, uv_loops) = match self.chain(surf, fid, &loops)? {
            Some(u) => (surf.clone(), sid, u),
            None => {
                // A sphere patch with a pole of its sphere on its boundary (a rounded box's
                // corner): set the sphere up with its poles away from the patch, as Ploceus's
                // own spheres are.
                let open = || {
                    let what = match surf {
                        Surface::Sphere { .. } => "a spherical face that covers a pole of its sphere (a ball, or a dome of half a ball or more)",
                        Surface::Cone { .. } => "a conical face that runs to the cone's point",
                        _ => "a face whose boundary goes round the surface without a seam edge",
                    };
                    KernelError::new(format!("face #{fid} is {what}, which Ploceus cannot read yet")).kind(crate::FaultKind::Unsupported).hint("split such faces in the CAD program before exporting (a ball into halves split across their flat sides, or smaller), or leave the part out")
                };
                let Surface::Sphere { frame, radius } = *surf else {
                    self.seamless = matches!(surf, Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Torus { .. })
                        || matches!(surf, Surface::Spline(sp) if sp.closed_u ^ sp.closed_v);
                    return Err(open());
                };
                self.pole = true;
                let mut dirs = Vec::new();
                for (lp, _) in &loops {
                    for (e, _) in lp {
                        let ed = &self.body.edges[e.ix()];
                        for k in 0..=8 {
                            dirs.push((ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0) - frame.origin).normalized());
                        }
                    }
                }
                let m = dirs.iter().fold(Vec3::ZERO, |a, d| a + *d).try_normalized().ok_or_else(open)?;
                if dirs.iter().any(|d| d.dot(m) < 0.1) {
                    return Err(open());
                }
                let turned = Surface::Sphere { frame: Frame::new(frame.origin, m.any_perpendicular(), -m), radius };
                let sid = self.body.add_surface(turned.clone());
                match self.chain(&turned, fid, &loops)? {
                    Some(u) => {
                        self.pole = false;
                        (turned, sid, u)
                    }
                    None => return Err(open()),
                }
            }
        };
        let surf = &surf;
        // Bring every loop into the outer loop's window, the window to start in [0, 2pi).
        let per = (surf.u_period().is_some(), surf.v_period().is_some());
        // (The outer loop is the one the file marks as such, else the one that reaches furthest:
        // not just the first, which may be a hole.)
        let reach = |l: &(Vec<(EdgeId, bool, PCurve)>, bool, Vec2, Vec2)| (l.3.x - l.2.x) * (l.3.y - l.2.y);
        let oi = uv_loops.iter().position(|l| l.1).unwrap_or_else(|| (0..uv_loops.len()).fold(0, |m, k| if reach(&uv_loops[k]) > reach(&uv_loops[m]) { k } else { m }));
        let shift_of = |lo: f64, hi: f64, wlo: f64, whi: f64| -> f64 {
            let mid = (lo + hi) / 2.0;
            if mid >= wlo - 1e-9 && mid <= whi + 1e-9 { 0.0 } else { ((wlo + whi) / 2.0 - mid) / TAU }.round() * TAU
        };
        let (olo, ohi) = (uv_loops[oi].2, uv_loops[oi].3);
        let base = v2(if per.0 { -(olo.x / TAU + 1e-9).floor() * TAU } else { 0.0 }, if per.1 { -(olo.y / TAU + 1e-9).floor() * TAU } else { 0.0 });
        let (wlo, whi) = (olo + base, ohi + base);
        let mut loops_pc: Vec<Vec<(EdgeId, bool, PCurve)>> = Vec::new();
        for (k, (lp, _, lo, hi)) in uv_loops.into_iter().enumerate() {
            let d = if k == oi { base } else { v2(if per.0 { shift_of(lo.x, hi.x, wlo.x, whi.x) } else { 0.0 }, if per.1 { shift_of(lo.y, hi.y, wlo.y, whi.y) } else { 0.0 }) };
            loops_pc.push(lp.into_iter().map(|(e, f, pc)| (e, f, if d.x != 0.0 || d.y != 0.0 { pc.shifted(d.x, d.y) } else { pc })).collect());
        }
        let face = self.body.add_face(shell, sid, sense, Tag::new("import", "face"), loops_pc);
        self.face_ids.push(fid);
        // The outer loop first: the one wound with the face in (u, v).
        let ls = self.body.faces[face.ix()].loops.clone();
        let areas: Vec<f64> = ls.iter().map(|&l| loop_uv_area(&self.body, l)).collect();
        let mut want = if sense { 1.0 } else { -1.0 };
        if !(0..ls.len()).any(|k| areas[k] * want > 0.0) && areas.iter().any(|a| a.abs() > 0.0) {
            // Every loop wound against the face: its orientation flag disagrees with its
            // boundary. Trust the boundary (its edges are shared with the neighbours, which
            // settle the rest), and turn the face over. On a sphere the parameters cannot
            // tell that from a face that covers the poles (more than half a ball): read so,
            // as the file has it, unless that was tried and does not make a solid.
            if matches!(surf, Surface::Sphere { .. }) && (!self.turned_spheres.contains(&fid) || ls.len() >= 2) {
                self.pole = true;
                self.big = true;
                return Err(KernelError::new(format!("face #{fid} is a spherical face that covers both poles of its sphere in a way Ploceus cannot read yet")).kind(crate::FaultKind::Unsupported).hint("split such faces in the CAD program before exporting (a ball into halves), or leave the part out"));
            }
            sense = !sense;
            self.body.faces[face.ix()].sense = sense;
            want = -want;
            heals.borrow_mut().add(Kind::LoopFlip, fid, 0.0);
        }
        let outers: Vec<usize> = (0..ls.len()).filter(|&k| areas[k] * want > 0.0).collect();
        match outers.as_slice() {
            [o] => {
                let mut order = vec![ls[*o]];
                order.extend(ls.iter().enumerate().filter(|(k, _)| k != o).map(|(_, l)| *l));
                self.body.faces[face.ix()].loops = order;
            }
            [] => return err(format!("face #{fid}'s boundary is wound against the face (its orientation flags disagree)")),
            _ => {
                // Several loops wound like an outside: the largest is the outside; the
                // others are reported by the checker.
                let big = *outers.iter().max_by(|a, b| areas[**a].abs().total_cmp(&areas[**b].abs())).unwrap();
                let mut order = vec![ls[big]];
                order.extend(ls.iter().enumerate().filter(|(k, _)| *k != big).map(|(_, l)| *l));
                self.body.faces[face.ix()].loops = order;
            }
        }
        Ok(())
    }

    /// Pcurves round each loop, each starting where the one before it ends; None when a
    /// loop does not close in (u, v) (it passes over a pole, or round the axis with no seam).
    #[allow(clippy::type_complexity)]
    fn chain(&mut self, surf: &Surface, fid: u32, loops: &[(Vec<(EdgeId, bool)>, bool)]) -> R<Option<Vec<(Vec<(EdgeId, bool, PCurve)>, bool, Vec2, Vec2)>>> {
        let mut uv_loops: Vec<(Vec<(EdgeId, bool, PCurve)>, bool, Vec2, Vec2)> = Vec::new();
        let at_cone_apex = |p: Vec3| match surf {
            Surface::Cone { frame, radius, half_angle } if half_angle.abs() > 1e-12 => {
                let v_apex = -radius / half_angle.dtan();
                let apex = frame.origin + frame.z * v_apex;
                p.distance(apex) < 1e-5 * radius.abs().max(1.0)
            }
            _ => false,
        };
        for (lp_raw, outer) in loops {
            // Rotate any conical loop that visits the apex so it starts and ends at the apex:
            // that keeps the singular u-jump at the closing seam instead of mid-loop.
            let mut lp = lp_raw.clone();
            if matches!(surf, Surface::Cone { .. }) && lp.len() > 1 {
                if let Some(rot) = lp.iter().position(|&(e, fwd)| {
                    let ed = &self.body.edges[e.ix()];
                    let t = if fwd { ed.t0 } else { ed.t1 };
                    at_cone_apex(ed.curve.eval(t))
                }) {
                    lp.rotate_left(rot);
                }
            }
            let mut out = Vec::new();
            let mut hint: Option<Vec2> = None;
            let mut first: Option<Vec2> = None;
            let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
            for &(e, fwd) in &lp {
                let ed = &self.body.edges[e.ix()];
                let (tf, tt) = if fwd { (ed.t0, ed.t1) } else { (ed.t1, ed.t0) };
                let c = ed.curve.clone();
                let p_start = c.eval(tf);
                let prev_apex = at_cone_apex(p_start);
                let h = if prev_apex {
                    surf.project(c.eval(0.5 * (tf + tt)))
                } else {
                    hint.unwrap_or_else(|| surf.project(p_start))
                };
                // The exact pcurve, if it starts where the loop is and runs on without
                // jumping a period (a projected one unwraps about a fixed point); else one
                // that follows the curve along.
                let per_u = surf.u_period().is_some();
                let per_v = surf.v_period().is_some();
                let smooth = |pc: &PCurve| {
                    let mut prev = pc.eval(tf);
                    (1..=32).all(|k| {
                        let q = pc.eval(tf + (tt - tf) * k as f64 / 32.0);
                        let du = (q.x - prev.x).abs();
                        let dv = (q.y - prev.y).abs();
                        let ok = (!per_u || du < PI) && (!per_v || dv < PI) && q.x.is_finite() && q.y.is_finite();
                        prev = q;
                        ok
                    })
                };
                let pc = crate::intersect::pcurve_for(&c, surf, tf, h)
                    .filter(|pc| (prev_apex || pc.eval(tf).distance(h) < 1.0 || hint.is_none()) && smooth(pc))
                    .unwrap_or_else(|| tracked(&c, surf, tf, tt, h));
                let pc = settled_ends(pc, &c, surf, tf, tt);
                let (s, z) = (pc.eval(tf), pc.eval(tt));
                // On a sphere, an edge that touches a pole (where u means nothing) needs the
                // sphere turned.
                if let Surface::Sphere { frame, .. } = surf
                    && over_pole(&c, (tf, tt), frame)
                {
                    return Ok(None);
                }
                first.get_or_insert(s);
                for k in 0..=8 {
                    let q = pc.eval(tf + (tt - tf) * k as f64 / 8.0);
                    lo = v2(lo.x.min(q.x), lo.y.min(q.y));
                    hi = v2(hi.x.max(q.x), hi.y.max(q.y));
                }
                hint = Some(z);
                // How far the edge's curve is from the face: sample at 48 intervals (a strict
                // superset of 6, 8, 12, 16 and 24) so we never under-report an oscillating
                // B-spline edge's tolerance to `check()` or downstream booleans.
                let mut dev: f64 = 0.0;
                for k in 0..=48 {
                    let t = tf + (tt - tf) * k as f64 / 48.0;
                    let uv = pc.eval(t);
                    dev = dev.max(surf.eval(uv.x, uv.y).distance(c.eval(t)));
                }
                if dev > self.max_face_dev.max(1e-3) {
                    return Err(KernelError::new(format!("face #{fid}: an edge is {dev:.2e} mm off the face's {}", surf.kind())).hint("the file's edges do not lie on their faces; export it again with a finer tolerance"));
                }
                let et = &mut self.body.edges[e.ix()].tol;
                *et = et.max(dev * 1.5);
                if dev > ploceus_geom::tol::LINEAR {
                    self.tolerant.push((fid, dev));
                }
                out.push((e, fwd, pc));
            }
            // The loop must close in (u, v): one that goes round the surface's axis has no
            // seam, or passes over a pole, which Ploceus's faces do not have.
            // Exception: a conical face meeting its apex closes in 3D at the apex even when
            // the incoming and outgoing u angles differ.
            if let (Some(a), Some(z)) = (first, hint)
                && (surf.u_period().is_some() || surf.v_period().is_some())
                && a.distance(z) > 1e-4
            {
                let cone_apex_ok = match surf {
                    Surface::Cone { frame, radius, half_angle } if half_angle.abs() > 1e-12 => {
                        let v_apex = -radius / half_angle.dtan();
                        let tol = 1e-5 * radius.abs().max(1.0);
                        (a.y - v_apex).abs() < tol && (z.y - v_apex).abs() < tol
                    }
                    _ => false,
                };
                let uv_gap_ok = (surf.u_period().is_none() || (a.x - z.x).abs() < 0.1)
                    && (surf.v_period().is_none() || (a.y - z.y).abs() < 0.1)
                    && surf.eval(a.x, a.y).distance(surf.eval(z.x, z.y)) <= self.max_face_dev.max(1e-3);
                if !cone_apex_ok && !uv_gap_ok {
                    return Ok(None);
                }
            }
            uv_loops.push((out, *outer, lo, hi));
        }
        Ok(Some(uv_loops))
    }

    fn finish(self, id: u32, heals: &RefCell<Heals>) -> R<Body> {
        let mut b = self.body;
        let mut pieces = self.pieces;
        if self.touching {
            for (new, was) in crate::step_heal::separate_touching(&mut b) {
                let whole = pieces.iter().find(|p| p.0 == was).map_or(was, |p| p.1);
                pieces.push((new, whole));
            }
        }
        // Faces that disagree with their neighbours about which side is outside, and a solid
        // written inside out: turned the right way.
        for f in crate::step_heal::orient_faces(&mut b) {
            heals.borrow_mut().add(Kind::FaceFlip, self.face_ids.get(f.ix()).copied().unwrap_or(0), 0.0);
        }
        if crate::step_heal::orient_shells(&mut b, &pieces) > 0 {
            heals.borrow_mut().add(Kind::InsideOut, id, 0.0);
        }
        let id_of = |f: FaceId| self.face_ids.get(f.ix()).copied().unwrap_or(0);
        let onto = crate::step_heal::edges_onto_faces(&mut b);
        // (One within the kernel's own resolution was no fault of the file's.)
        for (f, d) in onto.iter().filter(|o| o.1 > ploceus_geom::tol::LINEAR) {
            heals.borrow_mut().add(Kind::Onto, id_of(*f), *d);
        }
        for (f, d) in &self.tolerant {
            // (Not where its edge was put right.)
            if !onto.iter().any(|o| id_of(o.0) == *f && o.1 >= *d * 0.9) {
                heals.borrow_mut().add(Kind::Tolerant, *f, *d);
            }
        }
        for (i, f) in b.faces.iter_mut().enumerate() {
            f.tag = Tag::new("import", &format!("face({})", i + 1));
        }
        let r = check(&b);
        if !r.is_valid() {
            let mut ps = r.problems.clone();
            ps.truncate(3);
            return Err(KernelError::new(format!("solid #{id} in the STEP file is not a valid closed solid: {}", ps.join("; "))).hint("check the part in its CAD program (a closed solid, no gaps or overlapping faces) and export it again"));
        }
        Ok(b)
    }
}

/// Whether curve `c` between `ends` passes over a pole of a sphere set up on `frame`, or so close
/// that which side it passes on is round-off. (Anywhere along it: a fillet's corner can have one
/// in the middle of an edge.)
fn over_pole(c: &Curve, ends: (f64, f64), frame: &Frame) -> bool {
    const N: usize = 16;
    // The sine of the angle from the poles' axis.
    let off = |k: f64| (c.eval(ends.0 + (ends.1 - ends.0) * k / N as f64) - frame.origin).normalized().cross(frame.z).length();
    let at: Vec<f64> = (0..=N).map(|k| off(k as f64)).collect();
    (0..=N).filter(|&k| at[k] <= at[k.saturating_sub(1)] && at[k] <= at[(k + 1).min(N)]).any(|k| {
        let (mut lo, mut hi) = ((k as f64 - 1.0).max(0.0), (k as f64 + 1.0).min(N as f64));
        for _ in 0..48 {
            let (x, y) = (lo + (hi - lo) * 0.382, lo + (hi - lo) * 0.618);
            if off(x) < off(y) { hi = y } else { lo = x }
        }
        off((lo + hi) / 2.0).min(at[k]) < 1e-4
    })
}

/// Which of the spherical faces `big` (each read as most of a ball) make the solid run
/// through itself, or cover another face on the same ball. None when the solid is sound;
/// none listed when it is not and they have no part in it. `face_ids`: each face's entity.
fn misread_spheres(b: &Body, face_ids: &[u32], big: &std::collections::BTreeSet<u32>) -> Option<Vec<u32>> {
    let of = |f: usize| face_ids.get(f).copied().unwrap_or(0);
    let mut bad: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
    let v = crate::validate::validate(b);
    let mut sound = true;
    for p in v.of_kind(crate::validate::Kind::SelfIntersection) {
        sound = false;
        bad.extend(b.faces.iter().enumerate().filter(|(_, f)| p.faces.contains(&f.tag)).map(|(i, _)| of(i)));
    }
    // Two faces on one ball lie over each other without passing through each other: does the
    // middle of another face's largest triangle, seen from the centre, fall on this one?
    let ball = |f: usize| match b.surfaces[b.faces[f].surface.ix()] {
        Surface::Sphere { frame, radius } => Some((frame.origin, radius)),
        _ => None,
    };
    let m = crate::mesh::tessellate(b, &crate::mesh::MeshParams { chord_tol: 0.02, ..Default::default() });
    let corners = |t: &[u32; 3]| t.map(|i| m.positions[i as usize]);
    let mut middle: HashMap<usize, (f64, Vec3)> = HashMap::new();
    for (t, f) in m.triangles.iter().zip(&m.tri_face) {
        if ball(f.ix()).is_some() {
            let [p, q, r] = corners(t);
            let area = (q - p).cross(r - p).length();
            let e = middle.entry(f.ix()).or_insert((0.0, p));
            if area > e.0 {
                *e = (area, (p + q + r) / 3.0);
            }
        }
    }
    for (t, f) in m.triangles.iter().zip(&m.tri_face) {
        let id = of(f.ix());
        let Some((o, r)) = ball(f.ix()) else { continue };
        if !big.contains(&id) || bad.contains(&id) {
            continue;
        }
        let [a, b2, c] = corners(t).map(|p| p - o);
        let over = middle.iter().any(|(g, (_, mid))| {
            let same = of(*g) != id && ball(*g).is_some_and(|(o2, r2)| o2.distance(o) < 1e-5 && (r2 - r).abs() < 1e-5);
            let d = *mid - o;
            // Inside the cone from the centre over the triangle.
            let s = [a.cross(b2).dot(d), b2.cross(c).dot(d), c.cross(a).dot(d)];
            same && d.dot(a + b2 + c) > 0.0 && (s.iter().all(|x| *x > 0.0) || s.iter().all(|x| *x < 0.0))
        });
        if over {
            sound = false;
            bad.insert(id);
        }
    }
    (!sound).then(|| bad.intersection(big).copied().collect())
}

/// The cone of a face past its cone's apex (STEP's cones go on through it, narrowing to the
/// point and widening again): the same surface set up from that side, as Ploceus's cones are,
/// widening along its own axis. Its outward normal is the same. None for a face on the near
/// side, or on both.
fn far_nappe(frame: &Frame, radius: f64, half_angle: f64, near: &[Vec3]) -> Option<Surface> {
    let ta = half_angle.dtan();
    let at: Vec<(f64, f64)> = near.iter().map(|p| (*p - frame.origin).dot(frame.z)).map(|h| (h, radius + h * ta)).collect();
    let (h, r) = at.iter().copied().min_by(|a, b| a.1.total_cmp(&b.1))?;
    if r > -1e-6 || at.iter().any(|x| x.1 > 1e-6) {
        return None;
    }
    Some(Surface::Cone { frame: Frame::new(frame.origin + frame.z * h, -frame.z, frame.x), radius: -r, half_angle })
}

/// `pc` with its ends where the edge comes from, on a spline surface that narrows to a point
/// there. Every (u, v) along the narrowed side is that one point, so projecting it may answer
/// with any of them: the edge would jump across the face at its very end, and the boundary
/// would seem to wind the other way.
fn settled_ends(pc: PCurve, c: &Curve, s: &Surface, tf: f64, tt: f64) -> PCurve {
    if !matches!(s, Surface::Spline(_)) {
        return pc;
    }
    let settled = |t: f64, other: f64| {
        let at = pc.eval(t);
        let (su, sv) = s.derivs(at.x, at.y);
        let near = pc.eval(t + (other - t) * 1e-4);
        let q = match (su.length() < 1e-9, sv.length() < 1e-9) {
            (true, false) => v2(near.x, at.y),
            (false, true) => v2(at.x, near.y),
            _ => return None,
        };
        (q.distance(at) > 1e-3 && s.eval(q.x, q.y).distance(s.eval(at.x, at.y)) < 1e-7).then_some(q)
    };
    let ends = (settled(tf, tt), settled(tt, tf));
    if ends == (None, None) {
        return pc;
    }
    let n = 64;
    let mut uv: Vec<Vec2> = (0..=n).map(|k| pc.eval(tf + (tt - tf) * k as f64 / n as f64)).collect();
    uv[0] = ends.0.unwrap_or(uv[0]);
    uv[n] = ends.1.unwrap_or(uv[n]);
    if tf > tt {
        uv.reverse();
    }
    let (t0, t1) = (tf.min(tt), tf.max(tt));
    PCurve::OnSurface { curve: c.clone(), surf: s.clone(), t_c: t0, uv_c: uv[0], slope: 0.0, vslope: 0.0, track: Some(Arc::new(Track { t0, t1, uv })) }
}

/// A pcurve that follows the curve's projection, sampled and unwrapped from `hint`: for
/// curves that are near the surface but not on it to the kernel's resolution.
fn tracked(c: &Curve, s: &Surface, tf: f64, tt: f64, hint: Vec2) -> PCurve {
    let (t0, t1) = if tf < tt { (tf, tt) } else { (tt, tf) };
    let n = 64;
    let mut uv = Vec::with_capacity(n + 1);
    let unwrap = |mut q: Vec2, near: Vec2| {
        if s.u_period().is_some() {
            q.x += ((near.x - q.x) / TAU).round() * TAU;
        }
        if s.v_period().is_some() {
            q.y += ((near.y - q.y) / TAU).round() * TAU;
        }
        q
    };
    // Unwrap from the end the loop arrives at.
    let ts: Vec<f64> = (0..=n).map(|k| tf + (tt - tf) * k as f64 / n as f64).collect();
    let mut prev = hint;
    let mut pts = Vec::with_capacity(n + 1);
    for &t in &ts {
        let q = unwrap(s.project(c.eval(t)), prev);
        pts.push(q);
        prev = q;
    }
    if tf > tt {
        pts.reverse();
    }
    uv.extend(pts);
    PCurve::OnSurface { curve: c.clone(), surf: s.clone(), t_c: t0, uv_c: uv[0], slope: 0.0, vslope: 0.0, track: Some(Arc::new(Track { t0, t1, uv })) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_part21() {
        let s = "ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('X'));\nENDSEC;\nDATA;\n#1 = CARTESIAN_POINT('a''b',(1.,2.5E1,-3.));\n#2=( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );\n/* c */ #3 = FOO(#1,$,*,(#1,#2),LENGTH_MEASURE(2.),.T.);\nENDSEC;\nEND-ISO-10303-21;\n";
        let e = parse(s).unwrap();
        assert_eq!(e.len(), 3);
        assert_eq!(e[&2].parts.len(), 3);
        let r = Reader::new(&e);
        assert_eq!(r.point(1).unwrap(), v3(1.0, 25.0, -3.0));
        assert!(matches!(e[&3].parts[0].1[4], P::Typed("LENGTH_MEASURE", _)));
    }

    /// A fillet's corner can have its sphere's pole in the middle of an edge, between any places
    /// one looks at.
    #[test]
    fn an_edge_over_a_pole_is_seen_wherever_on_it_the_pole_is() {
        let arc = |tilt: f64| {
            let z = v3(tilt.dcos(), 0.0, tilt.dsin());
            Curve::Circle { frame: Frame::from_normal(Vec3::ZERO, z), radius: 2.0 }
        };
        let pole = |c: &Curve| c.project(v3(0.0, 0.0, 2.0));
        for by in [0.1, 0.317, 0.5, 0.8713] {
            let c = arc(0.0);
            let t = pole(&c);
            assert!(over_pole(&c, (t - by, t + 1.0 - by), &Frame::WORLD), "{by}");
            let c = arc(1e-3);
            let t = pole(&c);
            assert!(!over_pole(&c, (t - by, t + 1.0 - by), &Frame::WORLD), "{by}");
        }
    }

    #[test]
    fn a_broken_file_is_refused_not_a_crash() {
        let of = |data: &str| parse(&format!("ISO-10303-21;\nDATA;\n{data}")).map(|_| ());
        assert!(of(&format!("#1=FOO({}", "(".repeat(200_000))).is_err());
        assert!(of("#1=FOO(.MILL").is_err());
        assert!(of("#1=FOO(\"0AF").is_err());
        assert!(of("#1=FOO('abc").is_err());
        assert!(expand(&[P::Num(1e10)], &[P::Num(0.0)]).is_err());
        assert_eq!(decode_step_str("caf\\S\\i"), "caf\u{e9}");
        assert_eq!(decode_step_str("a\\S\\\u{e9}b"), "a\u{e9}b");
    }

    #[test]
    fn clamping_keeps_the_curve() {
        // A uniform (unclamped) cubic: clamped, it is the same curve over its domain.
        let k: Vec<f64> = (0..9).map(|i| i as f64).collect();
        let c: Vec<Vec3> = (0..5).map(|i| v3(i as f64, (i * i) as f64 % 3.0, 0.0)).collect();
        let raw = SplineCurve::new(3, k.clone(), c.clone(), Vec::new(), false, 0.0);
        let (k2, c2, w2) = clamp(3, k, c, Vec::new());
        let cl = SplineCurve::new(3, k2, c2, w2, false, 0.0);
        assert_eq!(cl.domain(), raw.domain());
        for i in 0..=20 {
            let t = 3.0 + 2.0 * i as f64 / 20.0;
            assert!(cl.eval(t).distance(raw.eval(t)) < 1e-12, "{t}");
        }
    }
}
