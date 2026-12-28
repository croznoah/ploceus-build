//! Meshes from their files: STL, OBJ, 3MF, PLY and AMF.

use super::facets::Soup;
use super::xml::{Ev, Xml, plain};
use super::zip::Zip;
use crate::{FaultKind, KernelError};
use ploceus_geom::{Vec3, v3};
use std::collections::HashMap;

type R<T> = Result<T, KernelError>;

fn bad<T>(m: impl Into<String>) -> R<T> {
    Err(KernelError::new(m).kind(FaultKind::Unreadable))
}

/// The triangles of a flat outline of corners.
fn fan(s: &mut Soup, c: &[u32]) {
    // (Corner by corner: right for the convex faces modellers write, and what is concave is
    // flat, so the faces it is joined into are right all the same.)
    for i in 1..c.len().saturating_sub(1) {
        s.tris.push([c[0], c[i], c[i + 1]]);
    }
}

// ------------------------------------------------------------------ STL

pub fn stl(b: &[u8]) -> R<Vec<Soup>> {
    let count = b.get(80..84).map(|n| u32::from_le_bytes(n.try_into().unwrap()) as usize);
    // (Some binary files start with "solid" too: their length tells.)
    let binary = count.is_some_and(|n| b.len() >= 84 && (b.len() - 84) / 50 >= n && n > 0 && (!b.starts_with(b"solid") || (b.len() - 84) / 50 == n));
    if binary {
        let mut s = Soup::default();
        for t in b[84..].chunks_exact(50).take(count.unwrap_or(0)) {
            let n = |i: usize| f32::from_le_bytes(t[i..i + 4].try_into().unwrap()) as f64;
            let first = s.points.len() as u32;
            (0..3).for_each(|k| s.points.push(v3(n(12 + k * 12), n(16 + k * 12), n(20 + k * 12))));
            s.tris.push([first, first + 1, first + 2]);
        }
        return Ok(vec![s]);
    }
    let text = String::from_utf8_lossy(b);
    let head: String = text.trim_start().chars().take(5).collect();
    if !head.eq_ignore_ascii_case("solid") {
        return bad("this is not an STL file, or it is cut short");
    }
    let mut out: Vec<Soup> = vec![];
    for line in text.lines() {
        let line = line.trim();
        let mut w = line.split_whitespace();
        match w.next().map(str::to_ascii_lowercase).as_deref() {
            Some("solid") => out.push(Soup { name: line[5..].trim().to_string(), ..Default::default() }),
            Some("vertex") => {
                let n: Vec<f64> = w.filter_map(|x| x.parse().ok()).collect();
                let ([x, y, z], Some(s)) = (n.as_slice(), out.last_mut()) else { return bad(format!("a corner in the STL file is not three numbers: `{line}`")) };
                s.points.push(v3(*x, *y, *z));
                let n = s.points.len() as u32;
                if n % 3 == 0 {
                    s.tris.push([n - 3, n - 2, n - 1]);
                }
            }
            _ => {}
        }
    }
    out.retain(|s| !s.tris.is_empty());
    if out.is_empty() { bad("the STL file has no triangles in it") } else { Ok(out) }
}

// ------------------------------------------------------------------ OBJ

pub fn obj(b: &[u8]) -> R<Vec<Soup>> {
    let text = String::from_utf8_lossy(b);
    let mut points: Vec<Vec3> = vec![];
    let mut out: Vec<Soup> = vec![Soup::default()];
    // Groups are smoothing or material patches in many files: only objects are parts.
    for line in text.replace("\\\n", " ").replace("\\\r\n", " ").lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let n: Vec<f64> = w.take(3).filter_map(|x| x.parse().ok()).collect();
                let [x, y, z] = n.as_slice() else { return bad(format!("a corner in the OBJ file is not three numbers: `{line}`")) };
                points.push(v3(*x, *y, *z));
            }
            Some("o") => out.push(Soup { name: line.trim()[1..].trim().to_string(), ..Default::default() }),
            Some("f") => {
                let mut c = vec![];
                for x in w {
                    let i: i64 = x.split('/').next().and_then(|i| i.parse().ok()).unwrap_or(0);
                    let i = if i < 0 { points.len() as i64 + i } else { i - 1 };
                    if i < 0 || i as usize >= points.len() {
                        return bad(format!("a face in the OBJ file has a corner that is not there: `{line}`"));
                    }
                    c.push(i as u32);
                }
                fan(out.last_mut().unwrap(), &c);
            }
            _ => {}
        }
    }
    out.retain(|s| !s.tris.is_empty());
    if out.is_empty() {
        return bad("the OBJ file has no faces in it");
    }
    out.iter_mut().for_each(|s| own_points(s, &points));
    Ok(out)
}

/// An object with the corners it uses, of those of the whole file.
fn own_points(s: &mut Soup, all: &[Vec3]) {
    let mut of: HashMap<u32, u32> = HashMap::new();
    for i in s.tris.iter_mut().flatten() {
        *i = *of.entry(*i).or_insert_with(|| {
            s.points.push(all[*i as usize]);
            s.points.len() as u32 - 1
        });
    }
}

// ------------------------------------------------------------------ PLY

pub fn ply(b: &[u8]) -> R<Vec<Soup>> {
    let end = b.windows(10).position(|w| w == b"end_header").filter(|_| b.starts_with(b"ply"));
    let Some(end) = end else { return bad("this is not a PLY file, or it is cut short") };
    let head = String::from_utf8_lossy(&b[..end]).into_owned();
    let mut at = end + 10;
    while b.get(at).is_some_and(|c| *c != b'\n') {
        at += 1;
    }
    at += 1;
    struct Element {
        name: String,
        n: usize,
        /// Name, the type of a list's count, type.
        of: Vec<(String, Option<String>, String)>,
    }
    let (mut form, mut els) = (String::new(), Vec::<Element>::new());
    for l in head.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w.as_slice() {
            ["format", f, ..] => form = f.to_string(),
            ["element", name, n] => els.push(Element { name: name.to_string(), n: n.parse().unwrap_or(0), of: vec![] }),
            ["property", "list", c, t, name] => els.last_mut().into_iter().for_each(|e| e.of.push((name.to_string(), Some(c.to_string()), t.to_string()))),
            ["property", t, name] => els.last_mut().into_iter().for_each(|e| e.of.push((name.to_string(), None, t.to_string()))),
            _ => {}
        }
    }
    let (ascii, big) = (form == "ascii", form.contains("big"));
    let body = b.get(at..).unwrap_or_default();
    let text = if ascii { String::from_utf8_lossy(body).into_owned() } else { String::new() };
    let mut words = text.split_ascii_whitespace();
    let mut i = 0;
    let mut next = |kind: &str| -> Option<f64> {
        if ascii {
            return words.next()?.parse().ok();
        }
        let n = match kind {
            "char" | "uchar" | "int8" | "uint8" => 1,
            "short" | "ushort" | "int16" | "uint16" => 2,
            "double" | "float64" => 8,
            _ => 4,
        };
        let mut v = body.get(i..i + n)?.to_vec();
        i += n;
        if big {
            v.reverse();
        }
        Some(match kind {
            "char" | "int8" => v[0] as i8 as f64,
            "uchar" | "uint8" => v[0] as f64,
            "short" | "int16" => i16::from_le_bytes([v[0], v[1]]) as f64,
            "ushort" | "uint16" => u16::from_le_bytes([v[0], v[1]]) as f64,
            "int" | "int32" => i32::from_le_bytes(v.try_into().ok()?) as f64,
            "uint" | "uint32" => u32::from_le_bytes(v.try_into().ok()?) as f64,
            "double" | "float64" => f64::from_le_bytes(v.try_into().ok()?),
            _ => f32::from_le_bytes(v.try_into().ok()?) as f64,
        })
    };
    let mut s = Soup::default();
    for e in &els {
        for _ in 0..e.n {
            let (mut p, mut face) = (Vec3::ZERO, vec![]);
            for (name, list, kind) in &e.of {
                let short = || KernelError::new("the PLY file ends before all of its mesh").kind(FaultKind::Unreadable);
                if let Some(count) = list {
                    let n = next(count).ok_or_else(short)? as usize;
                    for _ in 0..n {
                        let v = next(kind).ok_or_else(short)?;
                        if name.starts_with("vertex_ind") {
                            face.push(v as u32);
                        }
                    }
                    continue;
                }
                let v = next(kind).ok_or_else(short)?;
                match name.as_str() {
                    "x" => p.x = v,
                    "y" => p.y = v,
                    "z" => p.z = v,
                    _ => {}
                }
            }
            match e.name.as_str() {
                "vertex" => s.points.push(p),
                "face" => fan(&mut s, &face),
                _ => {}
            }
        }
    }
    if s.tris.is_empty() { bad("the PLY file has points but no faces: it is a scan, not a surface") } else { Ok(vec![s]) }
}

// ------------------------------------------------------------------ 3MF

fn colour(s: &str) -> Option<[f64; 3]> {
    let h = s.trim().strip_prefix('#')?;
    let at = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).map(|x| x as f64 / 255.0);
    Some([at(0)?, at(2)?, at(4)?])
}

/// Three rows of a turn and a shift, as 3MF has them: a point is a row, times it.
#[derive(Clone, Copy)]
struct Move([f64; 12]);

impl Move {
    const NONE: Move = Move([1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]);
    fn read(s: Option<&str>) -> Move {
        let n: Vec<f64> = s.unwrap_or_default().split_whitespace().filter_map(|x| x.parse().ok()).collect();
        n.try_into().map_or(Move::NONE, Move)
    }
    fn at(&self, p: Vec3) -> Vec3 {
        let m = &self.0;
        let c = |k: usize| p.x * m[k] + p.y * m[3 + k] + p.z * m[6 + k] + m[9 + k];
        v3(c(0), c(1), c(2))
    }
    /// This one, then `o`.
    fn then(&self, o: &Move) -> Move {
        let zero = o.at(Vec3::ZERO);
        let row = |i: usize| o.at(v3(self.0[i], self.0[i + 1], self.0[i + 2])) - zero;
        let (x, y, z, t) = (row(0), row(3), row(6), o.at(v3(self.0[9], self.0[10], self.0[11])));
        Move([x.x, x.y, x.z, y.x, y.y, y.z, z.x, z.y, z.z, t.x, t.y, t.z])
    }
    fn mirrors(&self) -> bool {
        let m = &self.0;
        v3(m[0], m[1], m[2]).dot(v3(m[3], m[4], m[5]).cross(v3(m[6], m[7], m[8]))) < 0.0
    }
}

#[derive(Default)]
struct Object {
    soup: Soup,
    /// Other objects it is made of: the file and number of each, and where it goes.
    of: Vec<((String, u32), Move)>,
    support: bool,
}

#[derive(Default)]
struct Model {
    objects: HashMap<(String, u32), Object>,
    build: Vec<((String, u32), Move)>,
}

pub fn three_mf(b: &[u8]) -> R<Vec<Soup>> {
    let Some(z) = Zip::new(b) else { return bad("this is not a 3MF file, or it is cut short") };
    let text = |n: &str| z.get(n).map(|b| String::from_utf8_lossy(&b).into_owned());
    let main = text("_rels/.rels")
        .and_then(|t| Xml::new(&t).find_map(|e| match e {
            Ev::Open("Relationship", a, _) if a.get("Type").is_some_and(|t| t.ends_with("3dmodel")) => a.text("Target"),
            _ => None,
        }))
        .unwrap_or_else(|| "3D/3dmodel.model".into());
    let mut m = Model::default();
    let mut todo = vec![main.trim_start_matches('/').to_string()];
    let mut done: Vec<String> = vec![];
    while let Some(f) = todo.pop() {
        if done.contains(&f) || done.len() > 5000 {
            continue;
        }
        let Some(t) = text(&f) else {
            if done.is_empty() {
                return bad("the 3MF file has no model in it");
            }
            continue;
        };
        model(&t, &f, done.is_empty(), &mut m);
        done.push(f);
        // (Slicers keep each object in a file of its own.)
        let mut more: Vec<String> = m.objects.values().flat_map(|o| &o.of).chain(&m.build).map(|x| x.0.0.clone()).filter(|p| !done.contains(p)).collect();
        more.sort();
        more.dedup();
        todo.extend(more);
    }
    // Bambu Studio and OrcaSlicer keep the objects' names apart.
    let mut names: HashMap<u32, String> = HashMap::new();
    if let Some(t) = text("Metadata/model_settings.config") {
        let mut of = vec![];
        for e in Xml::new(&t) {
            match e {
                Ev::Open("object" | "part", a, false) => of.push(a.num("id").map(|x| x as u32)),
                Ev::Close("object" | "part") => _ = of.pop(),
                Ev::Open("metadata", a, _) if a.get("key") == Some("name") => {
                    if let (Some(Some(id)), Some(n)) = (of.last(), a.text("value")) {
                        names.entry(*id).or_insert(n);
                    }
                }
                _ => {}
            }
        }
    }
    let mut out = vec![];
    if m.build.is_empty() {
        let mut all: Vec<_> = m.objects.keys().filter(|k| !m.objects.values().any(|o| o.of.iter().any(|x| x.0 == **k))).cloned().collect();
        all.sort();
        m.build = all.into_iter().map(|k| (k, Move::NONE)).collect();
    }
    for (k, at) in &m.build {
        gather(&m, k, *at, "", &names, 0, &mut out);
    }
    if out.is_empty() && z.names().any(|n| n.ends_with(".gcode")) {
        return bad("the 3MF file holds a sliced print and no model").map_err(|e| e.hint("save the project itself from the slicer (Save Project), or import the file it was sliced from"));
    }
    if out.is_empty() { bad("the 3MF file has no mesh in it") } else { Ok(out) }
}

/// An object's meshes where they go.
fn gather(m: &Model, k: &(String, u32), at: Move, name: &str, names: &HashMap<u32, String>, deep: usize, out: &mut Vec<Soup>) {
    let Some(o) = m.objects.get(k).filter(|o| deep < 16 && !o.support) else { return };
    let own = Some(&o.soup.name).filter(|n| !n.is_empty()).or(names.get(&k.1)).map_or(name, String::as_str);
    if !o.soup.tris.is_empty() {
        let mut s = o.soup.clone();
        s.name = own.to_string();
        s.points.iter_mut().for_each(|p| *p = at.at(*p));
        if at.mirrors() {
            s.tris.iter_mut().for_each(|t| t.swap(1, 2));
        }
        out.push(s);
    }
    for (c, mv) in &o.of {
        gather(m, c, mv.then(&at), own, names, deep + 1, out);
    }
}

fn model(t: &str, file: &str, main: bool, m: &mut Model) {
    let mut scale = 1.0;
    let mut colours: HashMap<(String, usize), [f64; 3]> = HashMap::new();
    let mut group = (String::new(), 0);
    let mut at: Option<(u32, Object)> = None;
    let key = |a: super::xml::Attrs| {
        let path = a.text("path").map_or(file.to_string(), |p| p.trim_start_matches('/').to_string());
        a.num("objectid").map(|id| (path, id as u32))
    };
    let moved = |a: super::xml::Attrs, scale: f64| {
        let mut mv = Move::read(a.get("transform"));
        mv.0[9..].iter_mut().for_each(|x| *x *= scale);
        mv
    };
    for e in Xml::new(t) {
        match e {
            Ev::Open("model", a, _) => {
                scale = match a.get("unit") {
                    Some("micron") => 1e-3,
                    Some("centimeter") => 10.0,
                    Some("inch") => 25.4,
                    Some("foot") => 304.8,
                    Some("meter") => 1000.0,
                    _ => 1.0,
                }
            }
            Ev::Open("basematerials" | "colorgroup", a, _) => group = (a.get("id").unwrap_or_default().to_string(), 0),
            Ev::Open("base" | "color", a, _) => {
                if let Some(c) = a.get("displaycolor").or(a.get("color")).and_then(colour) {
                    colours.insert(group.clone(), c);
                }
                group.1 += 1;
            }
            Ev::Open("object", a, _) => {
                let colour = a.get("pid").and_then(|p| colours.get(&(p.to_string(), a.num("pindex").unwrap_or(0.0) as usize)).copied());
                let soup = Soup { name: a.text("name").unwrap_or_default(), colour, ..Default::default() };
                at = Some((a.num("id").unwrap_or(0.0) as u32, Object { soup, of: vec![], support: matches!(a.get("type"), Some("support" | "solidsupport" | "other")) }));
            }
            Ev::Open("vertex", a, _) => {
                if let (Some((_, o)), Some(x), Some(y), Some(z)) = (&mut at, a.num("x"), a.num("y"), a.num("z")) {
                    o.soup.points.push(v3(x, y, z) * scale);
                }
            }
            Ev::Open("triangle", a, _) => {
                if let (Some((_, o)), Some(x), Some(y), Some(z)) = (&mut at, a.num("v1"), a.num("v2"), a.num("v3")) {
                    o.soup.tris.push([x as u32, y as u32, z as u32]);
                }
            }
            Ev::Open("component", a, _) => {
                if let (Some((_, o)), Some(k)) = (&mut at, key(a)) {
                    o.of.push((k, moved(a, scale)));
                }
            }
            Ev::Open("item", a, _) if main => m.build.extend(key(a).map(|k| (k, moved(a, scale)))),
            Ev::Close("object") => {
                if let Some((id, o)) = at.take() {
                    m.objects.insert((file.to_string(), id), o);
                }
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------------ AMF

pub fn amf(b: &[u8]) -> R<Vec<Soup>> {
    let unpacked = super::zip::is(b).then(|| Zip::new(b).and_then(|z| z.names().next().and_then(|n| z.get(n)))).flatten();
    let text = String::from_utf8_lossy(unpacked.as_deref().unwrap_or(b)).into_owned();
    let (mut out, mut scale, mut said, mut p, mut c): (Vec<Soup>, f64, String, [f64; 3], [f64; 3]) = Default::default();
    scale = if scale == 0.0 { 1.0 } else { scale };
    let mut name = false;
    let mut mesh = false;
    for e in Xml::new(&text) {
        match e {
            Ev::Open("amf", a, _) => {
                scale = match a.get("unit") {
                    Some("inch") => 25.4,
                    Some("feet" | "foot") => 304.8,
                    Some("meter") => 1000.0,
                    Some("micron" | "micrometer") => 1e-3,
                    _ => 1.0,
                }
            }
            Ev::Open("object", ..) => out.push(Soup::default()),
            Ev::Open("mesh", ..) => mesh = true,
            Ev::Open("metadata", a, _) => name = a.get("type") == Some("name") && !mesh,
            Ev::Text(t) => said = plain(t.trim()),
            Ev::Close(tag) => {
                let n = || said.parse::<f64>().unwrap_or(0.0);
                match tag {
                    "x" => p[0] = n(),
                    "y" => p[1] = n(),
                    "z" => p[2] = n(),
                    "v1" => c[0] = n(),
                    "v2" => c[1] = n(),
                    "v3" => c[2] = n(),
                    "mesh" => mesh = false,
                    "metadata" if name => {
                        out.last_mut().into_iter().for_each(|s| s.name = said.clone());
                        name = false;
                    }
                    "coordinates" => out.last_mut().into_iter().for_each(|s| s.points.push(v3(p[0], p[1], p[2]) * scale)),
                    "triangle" => out.last_mut().into_iter().for_each(|s| s.tris.push(c.map(|x| x as u32))),
                    _ => {}
                }
                said.clear();
            }
            _ => {}
        }
    }
    out.retain(|s| !s.tris.is_empty());
    if out.is_empty() { bad("this is not an AMF file, or it has no mesh in it") } else { Ok(out) }
}
