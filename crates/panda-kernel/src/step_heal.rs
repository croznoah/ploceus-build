//! Healing on STEP import: what the reader mended in a file, counted for the digest, and the
//! repairs made to a solid once its faces are built (faces turned the wrong way round, a
//! solid inside out).

use crate::topo::{Body, FaceId};
use std::collections::BTreeMap;

/// What was healed: each kind of repair with how many, the largest size involved (a gap, a
/// deviation), and the first few STEP instances it was made on.
#[derive(Default, Debug, Clone)]
pub struct Heals {
    kinds: BTreeMap<Kind, (usize, f64, Vec<u32>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// A B-spline above degree 7 refitted at degree 5 (value: largest deviation, mm).
    Refit,
    /// An offset surface of a B-spline, fitted (value: fit tolerance, mm).
    OffsetFit,
    /// An offset of a plane, cylinder, cone, sphere or torus: exact, nothing lost.
    OffsetExact,
    /// A spherical face over a pole of its sphere, split into pieces (value: pieces).
    PoleSplit,
    /// An edge of no length (a pole or apex written as an edge), left out.
    Degenerate,
    /// Two vertices at (nearly) the same point joined (value: largest gap, mm).
    VertexJoin,
    /// Two faces with their own copies of one edge, joined (value: largest gap, mm).
    EdgeJoin,
    /// An edge that does not quite meet its vertices or lie on its faces, kept with a looser
    /// tolerance (value: largest gap, mm).
    Tolerant,
    /// A face whose orientation flag disagreed with its neighbours, turned over.
    FaceFlip,
    /// A face bound wound against its face, read the other way round.
    LoopFlip,
    /// A solid whose faces all pointed inward, turned outside out.
    InsideOut,
    /// A closed shell of a surface model (SHELL_BASED_SURFACE_MODEL), read as a solid.
    SurfaceModel,
    /// A face round a cylinder or cone with no seam edge (as Parasolid writes them), given a
    /// straight seam.
    Seam,
    /// A shell of a surface model that does not close, left out: it is no solid.
    OpenLeftOut,
}

impl Heals {
    pub fn add(&mut self, k: Kind, id: u32, value: f64) {
        let e = self.kinds.entry(k).or_insert((0, 0.0, Vec::new()));
        if e.2.contains(&id) && id != 0 {
            e.1 = e.1.max(value);
            return;
        }
        e.0 += 1;
        e.1 = e.1.max(value);
        if e.2.len() < 3 && id != 0 {
            e.2.push(id);
        }
    }
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }
    pub fn count(&self, k: Kind) -> usize {
        self.kinds.get(&k).map_or(0, |e| e.0)
    }
    pub fn merge(&mut self, o: &Heals) {
        for (k, (n, v, ids)) in &o.kinds {
            let e = self.kinds.entry(*k).or_insert((0, 0.0, Vec::new()));
            e.0 += n;
            e.1 = e.1.max(*v);
            for i in ids {
                if e.2.len() < 3 && !e.2.contains(i) {
                    e.2.push(*i);
                }
            }
        }
    }

    /// One line per kind of repair, in plain words.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (k, (n, v, ids)) in &self.kinds {
            let n = *n;
            let s = if n == 1 { "" } else { "s" };
            let at = if ids.is_empty() {
                String::new()
            } else {
                let mut t = ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(", ");
                if n > ids.len() {
                    t.push_str(", …");
                }
                format!(" ({t})")
            };
            let mm = |x: f64| if x < 1e-3 { format!("{x:.0e} mm") } else { format!("{x:.3} mm") };
            out.push(match k {
                Kind::Refit => format!("{n} B-spline{s} above degree 7 refitted at degree 5{at}, at most {} off", mm(*v)),
                Kind::OffsetFit => format!("{n} offset surface{s} of a B-spline fitted as a B-spline{at}, within {}", mm(*v)),
                Kind::OffsetExact => format!("{n} offset surface{s} of a plane, cylinder, cone, sphere or torus read exactly{at}"),
                Kind::PoleSplit => format!("{n} spherical face{s} over a pole of {} sphere split into {} pieces{at}", if n == 1 { "its" } else { "their" }, *v as usize),
                Kind::Degenerate => format!("{n} edge{s} of no length (a pole or point written as an edge) left out{at}"),
                Kind::VertexJoin => format!("{n} vertex pair{s} at the same point joined{at}, up to {} apart", mm(*v)),
                Kind::EdgeJoin => format!("{n} edge{s} written twice (once for each face) joined{at}, up to {} apart", mm(*v)),
                Kind::Tolerant => format!("{n} edge{s} up to {} off {} vertices or faces, kept with that tolerance{at}", mm(*v), if n == 1 { "its" } else { "their" }),
                Kind::FaceFlip => format!("{n} face{s} whose orientation disagreed with {} neighbours turned over{at}", if n == 1 { "its" } else { "their" }),
                Kind::LoopFlip => format!("{n} face boundar{} wound against {} face read the other way{at}", if n == 1 { "y" } else { "ies" }, if n == 1 { "its" } else { "their" }),
                Kind::InsideOut => format!("{n} solid{s} written inside out turned the right way{at}"),
                Kind::SurfaceModel => format!("{n} closed shell{s} of a surface model read as solid{s}{at}"),
                Kind::Seam => format!("{n} round face{s} with no seam edge given a straight seam{at}"),
                Kind::OpenLeftOut => format!("{n} open shell{s} of a surface model (surfaces, not a closed solid) left out{at}"),
            });
        }
        out
    }
}

/// Turn a face over: its normal the other way, every loop run backwards.
pub fn flip_face(b: &mut Body, f: FaceId) {
    let face = &mut b.faces[f.ix()];
    face.sense = !face.sense;
    let loops = face.loops.clone();
    for l in loops {
        b.loops[l.ix()].coedges.reverse();
        for c in b.loops[l.ix()].coedges.clone() {
            b.coedges[c.ix()].forward = !b.coedges[c.ix()].forward;
        }
    }
}

/// Make the faces of each shell agree about which side is outside: across every edge with
/// two faces, the two uses run opposite ways. Faces that disagree with most of their shell are
/// turned over. Returns the faces turned (none if the shell cannot be made to agree).
pub fn orient_faces(b: &mut Body) -> Vec<FaceId> {
    let uses = b.edge_uses();
    let nf = b.faces.len();
    // Neighbours: (other face, same direction across the edge).
    let mut nb: Vec<Vec<(usize, bool)>> = vec![Vec::new(); nf];
    for us in &uses {
        if us.len() != 2 {
            continue;
        }
        let (f0, f1) = (b.face_of_coedge(us[0]).ix(), b.face_of_coedge(us[1]).ix());
        if f0 == f1 {
            continue;
        }
        let same = b.coedges[us[0].ix()].forward == b.coedges[us[1].ix()].forward;
        nb[f0].push((f1, same));
        nb[f1].push((f0, same));
    }
    let mut flip: Vec<Option<bool>> = vec![None; nf];
    let mut out = Vec::new();
    for start in 0..nf {
        if flip[start].is_some() {
            continue;
        }
        // One connected group: flip[f] says whether f disagrees with `start`.
        let mut group = vec![start];
        flip[start] = Some(false);
        let mut k = 0;
        while k < group.len() {
            let f = group[k];
            k += 1;
            for &(g, same) in &nb[f] {
                let want = flip[f].unwrap() ^ same;
                match flip[g] {
                    None => {
                        flip[g] = Some(want);
                        group.push(g);
                    }
                    Some(x) if x != want => return Vec::new(),
                    _ => {}
                }
            }
        }
        // Turn the smaller side over.
        let odd: Vec<usize> = group.iter().copied().filter(|f| flip[*f] == Some(true)).collect();
        let turn: Vec<usize> = if 2 * odd.len() <= group.len() { odd } else { group.iter().copied().filter(|f| flip[*f] == Some(false)).collect() };
        for f in turn {
            out.push(FaceId(f as u32));
        }
    }
    for f in &out {
        flip_face(b, *f);
    }
    out
}

/// Turn a solid that points inward the right way: its first shell (the outside) must enclose
/// a positive volume, the others (voids) a negative one. Returns the shells turned.
pub fn orient_shells(b: &mut Body) -> usize {
    // Each face's share of its shell's volume (worked out in parallel).
    let mut vols = vec![0.0; b.shells.len()];
    for (f, r) in crate::mass::all_integrals(b).iter().enumerate() {
        vols[b.faces[f].shell.ix()] += r[0];
    }
    let mut n = 0;
    for (s, v) in vols.iter().enumerate() {
        let want_positive = s == 0;
        if (*v > 0.0) != want_positive && v.abs() > 0.0 {
            for f in b.shells[s].faces.clone() {
                flip_face(b, f);
            }
            n += 1;
        }
    }
    n
}
