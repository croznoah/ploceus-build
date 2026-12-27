//! `landing-models <out dir>`: what the landing page draws, from the kernel.
//!
//! A file is a JSON header (its length first, u32, padded to 4 bytes) and the arrays it points into:
//! positions as i16 over `scale`, normals as i8, triangles, edges, and for a part that moves its poses.

use ploceus_eval::{Model, asked, evaluate, motion::world_pose};
use ploceus_geom::{Frame, Vec3};
use ploceus_kernel::{Body, Mesh, MeshParams, tessellate};
use std::collections::HashMap;
use std::path::Path;

/// Bytes, each array at a multiple of 4.
#[derive(Default)]
struct Out {
    head: Vec<String>,
    data: Vec<u8>,
    /// The motions so far: what is fixed together has one.
    ways: HashMap<Vec<u8>, usize>,
}

#[derive(Clone, Default)]
struct Soup {
    at: Vec<Vec3>,
    normal: Vec<Vec3>,
    index: Vec<u32>,
    /// The edges of the shape, in pairs.
    line: Vec<u32>,
}

impl Out {
    fn put(&mut self, bytes: impl IntoIterator<Item = u8>) -> usize {
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let at = self.data.len();
        self.data.extend(bytes);
        at
    }

    fn mesh(&mut self, name: &str, color: u32, scale: f64, s: &Soup, more: &str) {
        let q = |x: f64| ((x / scale).clamp(-1.0, 1.0) * 32767.0).round() as i16;
        let v = self.put(s.at.iter().zip(&s.normal).flat_map(|(p, n)| {
            let mut b = Vec::with_capacity(12);
            [p.x, p.y, p.z].iter().for_each(|x| b.extend(q(*x).to_le_bytes()));
            b.extend([0, 0]);
            [n.x, n.y, n.z].iter().for_each(|x| b.push((x.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8));
            b.push(0);
            b
        }));
        let wide = s.at.len() > 65535;
        let mut list = |l: &[u32]| self.put(l.iter().flat_map(|i| if wide { i.to_le_bytes().to_vec() } else { (*i as u16).to_le_bytes().to_vec() }));
        let (i, e) = (list(&s.index), list(&s.line));
        self.head.push(format!(
            r##"{{"name":"{name}","color":"#{color:06x}","v":{v},"n":{},"i":{i},"count":{},"e":{e},"lines":{},"wide":{wide}{more}}}"##,
            s.at.len(),
            s.index.len(),
            s.line.len()
        ));
    }

    fn save(self, dir: &Path, name: &str, scale: f64) {
        let mut h = format!(r#"{{"scale":{scale},"meshes":[{}]}}"#, self.head.join(","));
        while h.len() % 4 != 0 {
            h.push(' ');
        }
        let mut b = (h.len() as u32).to_le_bytes().to_vec();
        b.extend(h.as_bytes());
        b.extend(self.data);
        std::fs::write(dir.join(format!("{name}.bin")), &b).unwrap();
        println!("{name}: {} KB", b.len() / 1024);
    }
}

fn read(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    std::fs::read_to_string(root.join(format!("landing/designs/{name}.weave"))).unwrap_or_else(|_| panic!("no design {name}"))
}

fn build(src: &str, run: asked::Run) -> Model {
    let m = asked::with(run, || evaluate(src));
    assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, src, "design.weave"));
    m
}

fn size(m: &Model) -> f64 {
    m.parts.iter().filter_map(|p| p.body.as_ref()?.bounds()).flat_map(|(a, b)| [a.x, a.y, a.z, b.x, b.y, b.z]).fold(1.0, |s: f64, x| s.max(x.abs())) * 1.02
}

fn fine(scale: f64) -> MeshParams {
    MeshParams { chord_tol: scale / 1400.0, max_angle: 0.3 }
}

/// Smooth within a face, sharp between them, with a line where two meet (but not where one goes on
/// as the other), as the app has it.
fn soup(body: &Body, m: &Mesh, keep: impl Fn(usize) -> bool) -> Soup {
    let mut sum: HashMap<(u32, u32), Vec3> = HashMap::new();
    let turn = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| m.positions[i as usize]);
        (b - a).cross(c - a)
    };
    for (t, f) in m.triangles.iter().zip(&m.tri_face) {
        t.iter().for_each(|i| *sum.entry((f.0, *i)).or_insert(Vec3::ZERO) += turn(t));
    }
    let (mut out, mut seen) = (Soup::default(), HashMap::new());
    for (k, (t, f)) in m.triangles.iter().zip(&m.tri_face).enumerate() {
        if !keep(k) {
            continue;
        }
        for i in t {
            let at = *seen.entry((f.0, *i)).or_insert_with(|| {
                out.at.push(m.positions[*i as usize]);
                out.normal.push(sum[&(f.0, *i)].try_normalized().unwrap_or(Vec3::Z));
                out.at.len() as u32 - 1
            });
            out.index.push(at);
        }
    }
    let mut met: HashMap<(u32, u32), usize> = HashMap::new();
    for (k, t) in m.triangles.iter().enumerate() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let Some(other) = met.insert((a.min(b), a.max(b)), k) else { continue };
            let (f, g) = (m.tri_face[other], m.tri_face[k]);
            if f != g && keep(other) && !body.surface_of(f).same_domain(body.surface_of(g), 1e-6) {
                out.line.extend([seen[&(f.0, a)], seen[&(f.0, b)]]);
            }
        }
    }
    out
}

/// What a part without a colour is drawn in, and what is bought and of no known stuff (as the app does).
const DEFAULT: u32 = 0x4a6fa1;
const STEEL: u32 = 0xbfc6d0;

fn drawn(word: &str) -> u32 {
    ploceus_eval::catalog::material(word).map_or(STEEL, |m| m.0)
}

fn hex(s: &str) -> u32 {
    u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(DEFAULT)
}

/// What a feature of a bought part is made of, by the innermost name `look` has.
fn made_of<'a>(feature: &str, look: &'a [(String, String)]) -> &'a str {
    let whole = look.iter().find(|l| l.0.is_empty()).map_or("steel", |l| l.1.as_str());
    feature.rsplit('.').find_map(|n| look.iter().find(|l| l.0 == n)).map_or(whole, |l| l.1.as_str())
}

fn coloured(out: &mut Out, name: &str, body: &Body, mesh: &Mesh, look: &[(String, String)], scale: f64, place: Option<&Frame>, more: &str) {
    let mut by: Vec<(&str, Vec<bool>)> = vec![];
    for (k, f) in mesh.tri_face.iter().enumerate() {
        let w = made_of(&body.faces[f.0 as usize].tag.feature, look);
        let i = by.iter().position(|b| b.0 == w).unwrap_or_else(|| {
            by.push((w, vec![false; mesh.triangles.len()]));
            by.len() - 1
        });
        by[i].1[k] = true;
    }
    for (word, is) in by {
        let mut s = soup(body, mesh, |k| is[k]);
        if let Some(f) = place {
            s.at.iter_mut().for_each(|p| *p = f.to_world(*p));
            s.normal.iter_mut().for_each(|n| *n = f.dir_to_world(*n));
        }
        out.mesh(name, drawn(word), scale, &s, more);
    }
}

/// How a part moves, as a mesh's header says it: nothing if it stands still.
fn way(out: &mut Out, m: &Model, part: &str, poses: &[HashMap<String, f64>]) -> String {
    let mut last = [0.0; 4];
    let bytes: Vec<u8> = poses
        .iter()
        .flat_map(|v| {
            let v = v.iter().map(|(k, x)| (k.as_str(), *x)).collect();
            let f = world_pose(&m.joints, part, &v);
            let mut q = turn(&f);
            if q.iter().zip(&last).map(|(a, b)| a * b).sum::<f64>() < 0.0 {
                q = q.map(|x| -x);
            }
            last = q;
            let q = q.into_iter().flat_map(|x| ((x * 32767.0) as i16).to_le_bytes());
            q.chain([f.origin.x, f.origin.y, f.origin.z].into_iter().flat_map(|x| (x as f32).to_le_bytes())).collect::<Vec<_>>()
        })
        .collect();
    if bytes.chunks(20).all(|b| b == &bytes[..20]) {
        return String::new();
    }
    let at = match out.ways.get(&bytes) {
        Some(at) => *at,
        None => {
            let at = out.put(bytes.iter().copied());
            out.ways.insert(bytes, at);
            at
        }
    };
    format!(r#","pose":{at},"poses":{}"#, poses.len())
}

/// Every part and piece of hardware, and how each moves as the inputs go as far as `turns` says.
fn whole(dir: &Path, name: &str, turns: &[(&str, f64)], frames: usize) {
    let src = read(name);
    let m = build(&src, asked::Run::known());
    let scale = size(&m);
    let mut out = Out::default();
    let poses: Vec<HashMap<String, f64>> = (0..frames)
        .map(|k| {
            let spec: Vec<String> = turns.iter().map(|(p, t)| format!("{p}={}", t * k as f64 / frames as f64)).collect();
            ploceus_eval::loops::read_pose(&m, &spec.join(",")).unwrap().into_iter().collect()
        })
        .collect();
    for p in &m.parts {
        let Some(body) = p.body.as_ref().filter(|_| !p.outside()) else { continue };
        let mesh = tessellate(body, &fine(scale));
        let more = way(&mut out, &m, &p.name, &poses);
        let own = m.hardware.iter().find(|h| h.part.as_deref() == Some(&p.name) && !h.look.is_empty());
        match own {
            Some(h) if p.color.is_none() => coloured(&mut out, &p.name, body, &mesh, &h.look, scale, None, &more),
            _ => out.mesh(&p.name, p.color.as_deref().map_or_else(|| if p.bought { drawn(p.material.as_deref().unwrap_or("steel")) } else { DEFAULT }, hex), scale, &soup(body, &mesh, |_| true), &more),
        }
    }
    // Named by the part whose holes it goes in, and moving with it.
    for h in &m.hardware {
        let (Some(design), Some((on, _))) = (&h.design, h.at.first()) else { continue };
        let b = build(design, asked::Run::known());
        let Some(body) = b.parts.first().and_then(|p| p.body.as_ref()) else { continue };
        let mesh = tessellate(body, &fine(scale));
        let more = way(&mut out, &m, on, &poses);
        for (_, f) in &h.placed {
            coloured(&mut out, &format!("hardware:{on}"), body, &mesh, &h.look, scale, Some(f), &more);
        }
    }
    out.save(dir, name, scale);
}

/// A frame's rotation as a quaternion, x y z w.
fn turn(f: &Frame) -> [f64; 4] {
    let m = [[f.x.x, f.y.x, f.z.x], [f.x.y, f.y.y, f.z.y], [f.x.z, f.y.z, f.z.z]];
    let t = m[0][0] + m[1][1] + m[2][2];
    if t > 0.0 {
        let s = (t + 1.0).sqrt() * 2.0;
        return [(m[2][1] - m[1][2]) / s, (m[0][2] - m[2][0]) / s, (m[1][0] - m[0][1]) / s, s / 4.0];
    }
    let i = (0..3).max_by(|a, b| m[*a][*a].total_cmp(&m[*b][*b])).unwrap();
    let (j, k) = ((i + 1) % 3, (i + 2) % 3);
    let s = (1.0 + m[i][i] - m[j][j] - m[k][k]).sqrt() * 2.0;
    let mut q = [0.0; 4];
    q[i] = s / 4.0;
    q[j] = (m[j][i] + m[i][j]) / s;
    q[k] = (m[k][i] + m[i][k]) / s;
    q[3] = (m[k][j] - m[j][k]) / s;
    q
}

fn main() {
    let dir = std::env::args().nth(1).expect("landing-models <out dir>");
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    // (Until all of it is back where it was: two turns of what comes out.)
    whole(dir, "actuator", &[("shaft", 360.0 * 9.0)], 240);
}
