//! What a part's page has only for water: each thing asked of what it holds or how it drains to pick
//! from, with the water itself in the view, poured in or running out; where it runs over or stays,
//! what to do about it, and what all that assumes.
use super::answers::{self, figures};
use super::panel::*;
use super::stability::{posed, side};
use super::tested::{self, How, Pick, Row, Tested};
use super::vibration::{self, List, Shown};
use super::*;
use crate::moving;
use crate::viewer::FieldSurface;
use glam::{Quat, Vec2};
use ploceus_sim::solidmesh::SolidMesh;
use ploceus_sim::water::{self as engine, SpillTo, WaterOptions};
use std::sync::{Arc, OnceLock};

pub(super) const OVER: &str = "Where it runs over";
pub(super) const STAYS: &str = "Where it stays";
pub(super) const OUT: &str = "Where it runs out";

const G: f32 = 9806.65;
/// How freely water goes through a hole. (As the build has it.)
const FLOW: f32 = 0.61;
/// How deep water stands over a hole 1 mm wide before it goes through, mm.
const CLINGS: f32 = 29.37;
/// Shallower than this is only wet.
const FILM: f32 = 0.2;
const SKY: f32 = f32::INFINITY;

/// Some of the air over the part that fills: its place on the map, what is under and over it.
#[derive(Clone, Copy, Debug)]
struct Spot {
    x: u32,
    y: u32,
    base: f32,
    top: f32,
    /// How low the water over it gets with its holes open.
    open: f32,
}

#[derive(Clone, Copy, Debug)]
struct Hole {
    at: Vec3,
    wide: f32,
}

/// Where a pool runs over.
#[derive(Clone, Debug)]
struct Rim {
    at: Vec3,
    way: Vec2,
    /// It does all the way round at once.
    round: bool,
    /// Through an opening with more of the part over it.
    under: bool,
    /// Where that water leaves the part, if it does.
    off: Option<Vec3>,
}

#[derive(Clone, Debug)]
struct Pool {
    cells: Vec<Spot>,
    level: f32,
    lowest: Vec3,
    holes: Vec<Hole>,
    /// What it holds with its holes shut, and what the build says stays, mm³.
    full: f32,
    left: f32,
    /// How long its holes run, s.
    time: Option<f32>,
    rim: Rim,
    /// How high the water is after so long.
    runs: Vec<(f32, f32)>,
}

impl Pool {
    fn deep(&self) -> f32 {
        self.level - self.lowest.z
    }
    fn volume(&self, cell: f32, at: impl Fn(&Spot) -> f32) -> f32 {
        self.cells.iter().map(|c| (at(c).min(c.top) - c.base).max(0.)).sum::<f32>() * cell * cell
    }
    /// What stays in it when all that runs out by itself has: of what the build calls held.
    fn holds(&self, cell: f32) -> f32 {
        self.volume(cell, |c| c.open)
    }
    /// How high water stands when that much of it is in there.
    fn filled(&self, cell: f32, much: f32) -> f32 {
        let (mut lo, mut hi) = (self.lowest.z, self.level);
        for _ in 0..18 {
            let mid = (lo + hi) / 2.;
            if self.volume(cell, |c| c.open.min(mid)) < much { lo = mid } else { hi = mid }
        }
        hi
    }
    /// The lowest its holes let it down to, were they so wide: water clings in small ones.
    fn stops(&self, wide: impl Fn(&Hole) -> f32) -> f32 {
        self.holes.iter().map(|h| h.at.z + CLINGS / wide(h)).fold(self.level, f32::min)
    }
    /// How it runs out through holes that wide.
    fn runs(&self, cell: f32, wide: impl Fn(&Hole) -> f32) -> Vec<(f32, f32)> {
        const STEPS: usize = 160;
        let to = self.stops(&wide);
        let long = (self.level - to).max(0.).sqrt();
        let mut out = vec![(0., self.level)];
        let mut t = 0.;
        // (In even steps of the root of its height, as it goes slower and slower.)
        for i in (0..STEPS).rev() {
            let s = (i as f32 + 0.5) / STEPS as f32 * long;
            let z = to + s * s;
            let area = self.cells.iter().filter(|c| c.base < z && c.top > z && c.open < z).count() as f32 * cell * cell;
            let q: f32 = self.holes.iter().map(|h| {
                let w = wide(h);
                FLOW * std::f32::consts::FRAC_PI_4 * w * w * (2. * G * (z - h.at.z - CLINGS / w).max(0.)).sqrt()
            }).sum();
            t += area * 2. * s * long / STEPS as f32 / q.max(1e-6);
            let s = i as f32 / STEPS as f32 * long;
            out.push((t, to + s * s));
        }
        out
    }
    /// How high it is after so long.
    fn after(&self, t: f32) -> f32 {
        let i = self.runs.partition_point(|r| r.0 <= t);
        let (Some(a), Some(b)) = (self.runs.get(i.wrapping_sub(1)), self.runs.get(i)) else { return self.runs.last().map_or(self.level, |r| if i == 0 { self.level } else { r.1 }) };
        a.1 + (b.1 - a.1) * ((t - a.0) / (b.0 - a.0).max(1e-9)).clamp(0., 1.)
    }
}

/// The water on a part as it stands there, or posed.
#[derive(Debug)]
pub(super) struct Flooded {
    cell: f32,
    nx: usize,
    from: Vec2,
    /// What is solid in each column, from the bottom: every surface over it.
    column: Vec<usize>,
    at: Vec<f32>,
    pools: Vec<Pool>,
    lo: Vec3,
    hi: Vec3,
    pose: (Quat, Vec3),
    /// It stands on the table, and a hole of it is shut by that.
    stands: bool,
    shut: bool,
}

impl Flooded {
    fn of(b: &Build, part: &str, pose: (Quat, Vec3), stands: bool) -> Option<Flooded> {
        let p = b.part(part)?;
        let tris: Vec<[Vec3; 3]> = p.tris.iter().map(|t| t.map(|v| pose.0 * v + pose.1)).collect();
        let (lo, hi) = tris.iter().flatten().fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
        let mesh = SolidMesh::new(tris.iter().flatten().map(|v| ploceus_geom::v3(v.x as f64, v.y as f64, v.z as f64)).collect(), (0..tris.len() as u32).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect());
        let r = engine::analyse(&mesh, &WaterOptions { on_counter: stands, ..Default::default() });
        let v = |p: ploceus_geom::Vec3| Vec3::new(p.x as f32, p.y as f32, p.z as f32);
        let cell = if r.cell > 0. { r.cell as f32 } else { ((hi - lo).truncate().max_element() / 200.).max(0.25) };
        let (nx, ny) = (((hi.x - lo.x) / cell).ceil() as usize + 4, ((hi.y - lo.y) / cell).ceil() as usize + 4);
        let from = lo.truncate() + Vec2::new(-1.4629, -1.4381) * cell;
        let (column, at) = mesh.crossings(from.x as f64, from.y as f64, cell as f64, nx, ny);
        let mut out = Flooded { cell, nx, from, column, at: at.into_iter().map(|z| z as f32).collect(), pools: vec![], lo, hi, pose, stands, shut: r.notes.iter().any(|n| n.contains("reaches the counter")) };
        let plugs = out.plugs();
        out.pools = r.basins.iter().filter_map(|x| {
            let holes: Vec<Hole> = x.drains.iter().map(|d| Hole { at: v(d.at), wide: round(d.diameter_mm as f32) }).collect();
            let level = x.level as f32;
            let cells = out.joined(&plugs, v(x.lowest), level, &holes)?;
            let mid = cells.iter().map(|c| out.xy(c.x as usize, c.y as usize)).sum::<Vec2>() / cells.len() as f32;
            let off = if let SpillTo::OffPart(p) | SpillTo::Under(p) = x.spills_to { Some(v(p)) } else { None };
            let rim = out.rim(&cells, level, mid, v(x.sill), off);
            let mut pool = Pool { cells, level, lowest: v(x.lowest), holes, full: x.volume as f32, left: x.left as f32, time: x.drain_time_s.map(|t| t as f32), rim, runs: vec![] };
            if let Some(t) = pool.time {
                // (As long as the build says.)
                let mut runs = pool.runs(cell, |h| h.wide);
                let own = runs.last().map_or(0., |r| r.0);
                if own > 0. && t.is_finite() {
                    runs.iter_mut().for_each(|r| r.0 *= t / own);
                }
                pool.runs = runs;
            }
            Some(pool)
        }).collect();
        Some(out)
    }

    fn xy(&self, x: usize, y: usize) -> Vec2 {
        self.from + Vec2::new(x as f32, y as f32) * self.cell
    }
    fn hits(&self, k: usize) -> &[f32] {
        &self.at[self.column[k]..self.column[k + 1]]
    }
    fn beside(&self, k: usize) -> impl Iterator<Item = usize> + use<> {
        let (n, nx) = (self.column.len() - 1, self.nx);
        [(k % nx > 0, k.wrapping_sub(1)), (k % nx + 1 < nx, k + 1), (k >= nx, k.wrapping_sub(nx)), (k + nx < n, k + nx)].into_iter().filter(|x| x.0).map(|x| x.1)
    }
    /// It is solid there at that height.
    fn solid(&self, k: usize, z: f32) -> bool {
        let h = self.hits(k);
        let under = h.partition_point(|v| *v < z);
        if h.len() % 2 == 0 { under % 2 == 1 } else { under > 0 && under < h.len() }
    }
    /// Where nothing is over the table but the part is all round: how high its hole starts there.
    fn plugs(&self) -> HashMap<usize, f32> {
        let n = self.column.len() - 1;
        let mut seen: Vec<bool> = (0..n).map(|k| !self.hits(k).is_empty()).collect();
        let mut group = |k: usize| {
            let (mut all, mut i) = (vec![k], 0);
            seen[k] = true;
            while i < all.len() {
                for q in self.beside(all[i]) {
                    if !std::mem::replace(&mut seen[q], true) {
                        all.push(q);
                    }
                }
                i += 1;
            }
            all
        };
        group(0);
        let mut out = HashMap::new();
        for k in 0..n {
            if self.hits(k).is_empty() && !out.contains_key(&k) {
                let all = group(k);
                // (What is outside all of it has no edge round it.)
                if all.len() == 1 && (k % self.nx == 0 || k < self.nx) {
                    continue;
                }
                let z = all.iter().flat_map(|k| self.beside(*k)).filter_map(|q| self.hits(q).last()).copied().fold(SKY, f32::min);
                out.extend(all.into_iter().map(|k| (k, z)));
            }
        }
        out
    }
    /// The air of a column: over each floor in it, up to what is over that.
    fn air(&self, plugs: &HashMap<usize, f32>, k: usize) -> Vec<(f32, f32)> {
        if let Some(z) = plugs.get(&k) {
            return vec![(*z, SKY)];
        }
        let h = self.hits(k);
        let mut out = vec![];
        if h.is_empty() {
            return out;
        }
        if self.stands && h[0] - self.lo.z > 0.3 {
            out.push((self.lo.z, h[0]));
        }
        if h.len() % 2 == 0 {
            out.extend(h[1..h.len() - 1].chunks(2).map(|p| (p[0], p[1])));
        }
        out.push((h[h.len() - 1], SKY));
        out
    }
    /// All that fills together up to `level`, from its lowest place, and how low its holes let it.
    fn joined(&self, plugs: &HashMap<usize, f32>, lowest: Vec3, level: f32, holes: &[Hole]) -> Option<Vec<Spot>> {
        let to = |v: f32, n: usize| (v.round().max(0.) as usize).min(n - 1);
        let p = (lowest.truncate() - self.from) / self.cell;
        let (x, y) = (to(p.x, self.nx), to(p.y, (self.column.len() - 1) / self.nx));
        let first = y * self.nx + x;
        let a = self.air(plugs, first).into_iter().min_by(|a, b| (a.0 - lowest.z).abs().total_cmp(&(b.0 - lowest.z).abs()))?;
        let mut at: HashMap<(usize, u32), usize> = HashMap::from([((first, a.0.to_bits()), 0)]);
        let mut all = vec![(first, a)];
        let mut next: Vec<Vec<usize>> = vec![];
        let mut i = 0;
        while i < all.len() {
            let (k, (base, top)) = all[i];
            let mut mine = vec![];
            for q in self.beside(k) {
                for (b, c) in self.air(plugs, q) {
                    if level.min(c) - b > FILM && top.min(c) - base.max(b) >= 0.3 {
                        let n = *at.entry((q, b.to_bits())).or_insert_with(|| {
                            all.push((q, (b, c)));
                            all.len() - 1
                        });
                        mine.push(n);
                    }
                }
            }
            next.push(mine);
            i += 1;
        }
        // From its holes on, over what is in the way to them.
        let mut open = vec![if holes.is_empty() { level } else { SKY }; all.len()];
        let mut heap = std::collections::BinaryHeap::new();
        for (i, (k, (base, _))) in all.iter().enumerate() {
            let here = self.xy(k % self.nx, k / self.nx);
            if plugs.contains_key(k) && holes.iter().any(|h| here.distance(h.at.truncate()) <= h.wide.max(self.cell) * 2. && (h.at.z - base).abs() < 0.05) {
                open[i] = *base;
                heap.push(std::cmp::Reverse(((base * 1e4) as i64, i)));
            }
        }
        while let Some(std::cmp::Reverse((z, i))) = heap.pop() {
            if (open[i] * 1e4) as i64 != z {
                continue;
            }
            for &q in &next[i] {
                let v = open[i].max(all[q].1.0);
                if v < open[q] {
                    open[q] = v;
                    heap.push(std::cmp::Reverse(((v * 1e4) as i64, q)));
                }
            }
        }
        Some(all.iter().zip(open).map(|((k, (base, top)), open)| Spot { x: (k % self.nx) as u32, y: (k / self.nx) as u32, base: *base, top: *top, open: if open - base > FILM { open.min(level) } else { *base } }).collect())
    }

    /// Where it runs over: of an even rim, at its front, where that is seen.
    fn rim(&self, cells: &[Spot], level: f32, mid: Vec2, sill: Vec3, off: Option<Vec3>) -> Rim {
        let within: std::collections::HashSet<usize> = cells.iter().map(|c| c.y as usize * self.nx + c.x as usize).collect();
        let edge: Vec<usize> = within.iter().flat_map(|k| self.beside(*k)).filter(|k| !within.contains(k)).collect();
        let low = edge.iter().filter(|k| self.hits(**k).last().is_some_and(|z| *z < level + 0.3)).count();
        let round = off.is_some() && low as f32 > 0.6 * edge.len() as f32;
        let at = |p: Vec2| {
            let p = (p - self.from) / self.cell;
            (p.x > -0.5 && p.y > -0.5 && (p.x.round() as usize) < self.nx).then(|| p.y.round() as usize * self.nx + p.x.round() as usize).filter(|k| *k + 1 < self.column.len())
        };
        if round {
            // (Out from the middle, past the water, and past the part.)
            let mut p = mid;
            let way = Vec2::NEG_Y;
            let mut go = |on: &dyn Fn(usize) -> bool| {
                while at(p).is_some_and(on) {
                    p += way * self.cell;
                }
                p
            };
            let a = go(&|k| within.contains(&k));
            let z = go(&|k| !self.hits(k).is_empty());
            return Rim { at: a.extend(level), way, round, under: false, off: Some((z - way * self.cell).extend(level)) };
        }
        let under = at(sill.truncate()).is_some_and(|k| self.hits(k).last().is_some_and(|z| *z > level + 0.3));
        // (The middle of the low place, not the corner of it that is come to first.)
        let mut run: Vec<Vec2> = vec![sill.truncate()];
        let mut rest: Vec<Vec2> = if under { vec![] } else { edge.iter().filter(|k| self.hits(**k).last().is_some_and(|z| (*z - level).abs() < 0.1)).map(|k| self.xy(k % self.nx, k / self.nx)).collect() };
        let mut i = 0;
        while i < run.len() {
            let here = run[i];
            rest.retain(|p| {
                let near = p.distance(here) < 1.6 * self.cell;
                if near {
                    run.push(*p);
                }
                !near
            });
            i += 1;
        }
        let middle = run.iter().sum::<Vec2>() / run.len() as f32;
        let sill = run.iter().min_by(|a, b| a.distance(middle).total_cmp(&b.distance(middle))).map_or(sill, |p| p.extend(level));
        let way = (sill.truncate() - mid).normalize_or(Vec2::NEG_Y);
        // (Straight out over the side it is nearest.)
        let way = if under { way } else if way.x.abs() > way.y.abs() { Vec2::new(way.x.signum(), 0.) } else { Vec2::new(0., way.y.signum()) };
        let off = off.map(|o| {
            let mut p = sill.truncate();
            while !under && at(p).is_some_and(|k| !self.hits(k).is_empty()) {
                p += way * self.cell;
            }
            if under { o } else { (p - way * self.cell).extend(level) }
        });
        Rim { at: sill, way, round, under, off }
    }

    fn total(&self, of: impl Fn(&Pool) -> f32) -> f32 {
        self.pools.iter().map(of).sum()
    }
}

/// What is asked of it: ml, or seconds.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Ask {
    Hold(f32),
    Keep(f32),
    Leave(f32),
    Drain(f32),
}

/// One of those, with the water it is about.
#[derive(Clone, Debug)]
pub(super) struct Try {
    pub ask: Ask,
    /// What the build says of that. (Never: endless.)
    pub has: f32,
    pub bad: bool,
    part: &'static str,
    pub on: Arc<Flooded>,
}

impl Try {
    pub fn of(b: &Build, c: &crate::real::Check) -> Option<Try> {
        let what = c.text.split('(').next()?.trim();
        let (less, right) = answers::limit(&c.text)?;
        let much = answers::quantity(right)?.0 as f32;
        let ask = match what {
            "water_held" if less => Ask::Keep(much),
            "water_held" => Ask::Hold(much),
            "water_left" => Ask::Leave(much),
            "drain_time" => Ask::Drain(much),
            _ => return None,
        };
        let part = b.part(tested::arguments(&c.text).first()?)?.name;
        let vals = posed(b, &c.text)?;
        let pose = if vals.is_empty() { (Quat::IDENTITY, Vec3::ZERO) } else { moving::pose(b, part, &vals) };
        // (What another part holds up lets go through a hole; of what it holds as built, the build
        // has it on the table.)
        let low = |p: &crate::real::Part| p.tris.iter().flatten().map(|v| v.z).fold(f32::INFINITY, f32::min);
        let mine = b.part(part)?.tris.iter().flatten().map(|v| (pose.0 * *v + pose.1).z).fold(f32::INFINITY, f32::min);
        let stands = what == "water_held" && vals.is_empty() || !b.parts.iter().any(|p| p.name != part && low(p) < mine - 0.1);
        let has = has(&c.detail)?;
        Some(Try { ask, has, bad: c.pass == Some(false), part, on: Arc::new(Flooded::of(b, part, pose, stands)?) })
    }

    /// There is something to play.
    pub fn plays(&self) -> bool {
        match self.ask {
            Ask::Hold(_) | Ask::Keep(_) => self.on.total(|p| p.holds(self.on.cell)) > 1.,
            _ => self.stops() > 0.,
        }
    }
    /// When the last of its holes stops running.
    fn stops(&self) -> f32 {
        self.on.pools.iter().filter_map(|p| p.time).filter(|t| t.is_finite()).fold(0., f32::max)
    }
    /// Where its slider starts to be too much: past that it runs over, or it takes too long.
    fn from(&self) -> f32 {
        match self.ask {
            Ask::Hold(_) => self.has,
            Ask::Keep(m) => m,
            Ask::Drain(m) if self.bad => m,
            Ask::Leave(_) if self.bad => self.stops(),
            _ => f32::INFINITY,
        }
    }
    /// Where it is left to be looked at.
    fn asked(&self) -> f32 {
        match self.ask {
            Ask::Hold(m) => m,
            Ask::Keep(_) => self.has,
            Ask::Drain(m) if self.bad && self.has.is_finite() => m,
            _ => self.stops(),
        }
    }
    fn most(&self) -> f32 {
        let more = match self.ask {
            Ask::Hold(m) => m.max(self.has),
            Ask::Keep(m) => return self.has.max(1.2 * m),
            Ask::Drain(m) if self.bad => m.max(self.stops()),
            _ => self.stops(),
        };
        (1.2 * more).max(1e-3)
    }
    fn say(&self, v: f32) -> String {
        match self.ask {
            Ask::Hold(_) | Ask::Keep(_) => ml(v),
            _ => lasts(v),
        }
    }
    /// How high it stands over a place of a pool then.
    fn height(&self, p: &Pool, v: f32) -> impl Fn(&Spot) -> f32 + use<> {
        let cell = self.on.cell;
        let (up, stop, pours) = match self.ask {
            Ask::Hold(_) | Ask::Keep(_) => {
                let all = self.on.total(|p| p.holds(cell)).max(1e-3);
                (p.filled(cell, p.holds(cell) * (1000. * v / all).min(1.)), 0., true)
            }
            _ if p.holes.is_empty() => (p.level, p.level, false),
            _ => (p.after(v), p.stops(|h| h.wide), false),
        };
        move |c: &Spot| if pours { c.open.min(up) } else { c.open.max(up.max(stop)) }
    }

    /// Points round the part, and what runs off it, seen along `dir`.
    pub fn all(&self, b: &Build, dir: Vec3) -> Vec<Vec3> {
        let (q, t) = self.on.pose;
        b.part(self.part).map(|p| crate::assemble::plan::extremes(p, q.inverse() * dir).into_iter().map(|x| q * x + t).collect()).unwrap_or_default()
    }
    pub fn pose(&self, k: f32) -> moving::Pose {
        let (q, t) = self.on.pose;
        (self.part, Quat::IDENTITY.slerp(q, k), t * k)
    }
    /// The water is too far down in it, or shut in, to be seen from over it.
    pub fn deep(&self) -> bool {
        let Some(p) = self.on.pools.iter().max_by(|a, b| a.full.total_cmp(&b.full)) else { return false };
        let (lo, hi) = p.cells.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(l, h), c| (l.min(Vec2::new(c.x as f32, c.y as f32)), h.max(Vec2::new(c.x as f32, c.y as f32))));
        let over = p.cells.iter().filter(|c| c.top < SKY).count();
        p.deep() > 0.95 * (hi - lo).min_element() * self.on.cell || over * 4 > p.cells.len()
    }
}

/// A hole's width as it was drawn: on a grid it comes out a little off.
fn round(wide: f32) -> f32 {
    let near = (wide * 2.).round() / 2.;
    if (near - wide).abs() < 0.03 * wide { near } else { wide }
}

/// "water_held(x) is 39123 mm³", "drain_time is 3.3 s", "drain_time is never": in ml or seconds.
fn has(detail: &str) -> Option<f32> {
    let mut w = detail.split_once(" is ")?.1.split([' ', ':', ',']);
    let n = w.next()?;
    if n == "never" {
        return Some(f32::INFINITY);
    }
    let n: f32 = n.replace(',', "").parse().ok()?;
    Some(match w.next()? {
        "mm³" | "mm3" => n / 1000.,
        "cm³" | "cm3" | "ml" | "s" => n,
        "l" | "L" => n * 1000.,
        "ms" => n / 1000.,
        "min" => n * 60.,
        "h" => n * 3600.,
        _ => return None,
    })
}

pub(super) fn ml(v: f32) -> String {
    if v >= 1000. { format!("{} L", figures(((v / 10.).round() / 100.) as f64)) } else { format!("{} ml", figures(if v < 100. { (v * 10.).round() / 10. } else { v.round() } as f64)) }
}

pub(super) fn lasts(v: f32) -> String {
    match v {
        v if v < 10. => format!("{} s", figures(((v * 10.).round() / 10.) as f64)),
        v if v < 120. => format!("{} s", figures(v.round() as f64)),
        v => format!("{} min", figures((v / 60.).round() as f64)),
    }
}

// ---------------------------------------------------------------- what to do about it

/// What to do so that all of these pass that are of how it drains, or that it holds enough.
fn cure(of: &Try, all: &[Try]) -> Vec<(String, String)> {
    let on = &of.on;
    let cell = on.cell;
    let own = |a: &Try| a.bad && a.on.pose == on.pose && a.part == of.part;
    let mm = |v: f32| figures(v as f64);
    let Some(main) = on.pools.iter().max_by(|a, b| a.full.total_cmp(&b.full)) else {
        return if matches!(of.ask, Ask::Hold(_)) { vec![("Give it a floor with walls all round".into(), "Nothing on it holds water now.".into())] } else { vec![] };
    };
    if let Ask::Hold(_) = of.ask {
        let need = 1030. * all.iter().filter(|a| own(a)).filter_map(|a| if let Ask::Hold(m) = a.ask { Some(m) } else { None }).fold(0., f32::max);
        let mut out = vec![];
        if !main.holes.is_empty() {
            let many = main.holes.len() > 1;
            out.push((format!("Close the hole{} in its floor", if many { "s" } else { "" }), format!("Water runs out through {}.", if many { "them" } else { "it" })));
        }
        let holds = on.total(|p| p.full);
        if holds < need {
            let top = main.cells.iter().filter(|c| c.top == SKY).count().max(1) as f32 * cell * cell;
            let deep = main.deep();
            let more = (deep + (need - holds) / top).ceil();
            let tips = (on.pose.0 * Vec3::Z).z;
            let edge = side(main.rim.way);
            let edge = if matches!(edge, "left" | "right") { format!("its {edge} edge") } else { format!("its {edge}") };
            out.push(if main.rim.under {
                (format!("Close the opening at {edge}"), "Water runs out there first.".into())
            } else if tips < 0.999 {
                // (All of them, or it runs over the ends of those beside the low one.)
                let wall = ((need - holds) / top / tips.max(0.2)).ceil();
                (format!("Make its walls {} mm higher", mm(wall)), format!("Tipped this far, water runs over at {edge}."))
            } else if main.rim.round {
                (format!("Make it {} mm deep", mm(more)), format!("It is {} mm deep now.", mm(deep.round())))
            } else {
                (format!("Make it {} mm deep all round", mm(more)), format!("Water runs over at {edge} once it is {} mm deep.", mm(deep.round())))
            });
        }
        return out;
    }
    // How it drains: what stays may be no more than this, and it may take no longer.
    let mut most = f32::INFINITY;
    let mut soon = f32::INFINITY;
    let mut never = false;
    for a in all.iter().filter(|a| own(a)) {
        match a.ask {
            Ask::Keep(m) | Ask::Leave(m) => most = most.min(1000. * m),
            Ask::Drain(m) => (soon, never) = (soon.min(m), never || a.has.is_infinite()),
            Ask::Hold(_) => {}
        }
    }
    let mut out = vec![];
    // The pool that keeps most of what may not stay, or is slowest.
    let Some(p) = on.pools.iter().max_by(|a, b| a.left.total_cmp(&b.left).then(a.time.unwrap_or(0.).total_cmp(&b.time.unwrap_or(0.)))) else { return vec![] };
    let feet = || ("Raise it on feet".to_string(), "Water cannot get away under it when it stands flat.".to_string());
    if p.holes.is_empty() && on.shut {
        return vec![feet()];
    }
    // How many pools have no way out, and so share what may stay.
    let shut = on.pools.iter().filter(|p| p.holes.is_empty() && p.full > 100.).count();
    let had = p.holes.iter().map(|h| h.wide).fold(0., f32::max);
    let new = p.holes.is_empty();
    let mut as_if = p.clone();
    if new {
        as_if.holes = vec![Hole { at: p.lowest, wide: 8. }];
        as_if.cells.iter_mut().for_each(|c| c.open = c.base);
    }
    // (Wide enough that water goes through at all, and soon enough.)
    let late = |w: f32| as_if.runs(cell, |_| w).last().is_some_and(|r| r.0 > 0.9 * soon);
    let mut wide = if new || never { had.ceil().max(8.) } else { had };
    while wide < 60. && soon.is_finite() && late(wide) {
        wide = (wide + 1.).floor();
    }
    // What a dip beside its holes keeps goes only from there.
    let dip = p.holds(cell);
    let dips = !new && dip > most.min(0.02 * p.full).max(100.);
    let flat = |w: f32| as_if.volume(cell, |c| c.open.max(as_if.stops(|_| w)));
    let mut slope = None;
    if most.is_finite() && !dips && flat(wide.max(8.)) > 0.95 * most {
        // A floor that runs down to the hole keeps only what clings over it, wider the flatter it is.
        let share = 0.93 * most / (as_if.holes.len() * shut.max(1)) as f32 / std::f32::consts::PI;
        let steep = |w: f32| {
            let (r, h) = (w / 2., CLINGS / w);
            let (a, b, c) = (h.powi(3) / 3., r * h * h, r * r * h - share);
            if c >= 0. { 90. } else { (2. * a / ((b * b - 4. * a * c).sqrt() - b)).atan().to_degrees() }
        };
        wide = wide.max(8.);
        while wide < 20. && steep(wide) > 12. {
            wide = (wide + 1.).floor();
        }
        if steep(wide) > 30. {
            return vec![("Slope its floor out over an open side".into(), "Some water always stays over a hole.".into())];
        }
        slope = Some(steep(wide).ceil().max(2.));
    } else if most.is_finite() && !dips {
        wide = wide.max(8.);
    }
    let many = p.holes.len() > 1;
    if new {
        let a = if matches!(wide as i32, 8 | 11 | 18) { "an" } else { "a" };
        out.push(if shut > 1 { (format!("Put {a} {} mm hole in each pool", mm(wide)), "Water has no way out of them now.".into()) } else { (format!("Put {a} {} mm hole at its lowest point", mm(wide)), "Water has no way out of it now.".into()) });
    } else if dips {
        out.push((format!("Move the hole{} to its lowest point", if many { "s" } else { "" }), format!("{} stays in the dip beside {}.", ml(dip / 1000.), if many { "them" } else { "it" })));
    }
    if !new && wide > had + 0.3 {
        let why = if CLINGS / had > 4. { " Water clings in a hole that small." } else { "" };
        out.push((format!("Make the hole{} {} mm wide", if many { "s" } else { "" }, mm(wide)), format!("{} {} mm now.{why}", if many { "They are" } else { "It is" }, mm((had * 10.).round() / 10.))));
    }
    if let Some(s) = slope {
        let name = if new && shut > 1 { format!("Slope each floor {}° down to its hole", mm(s)) } else { format!("Slope its floor {}° down to the hole{}", mm(s), if many { "s" } else { "" }) };
        out.push((name, format!("On a flat floor {} mm of water stays.", mm(((CLINGS / wide) * 10.).round() / 10.))));
    }
    // (A hole through to the table is shut by it.)
    let air = |c: &Spot| { let h = on.hits(c.y as usize * on.nx + c.x as usize); h.first().is_some_and(|z| *z > on.lo.z + 0.5) };
    if new && on.stands && !p.cells.iter().any(|c| c.base < p.lowest.z + 1. && air(c)) {
        out.push(feet());
    }
    out
}

// ---------------------------------------------------------------- the page

/// What a page of water has picked, and how far along it is.
#[derive(Default)]
pub struct Wet {
    /// The part, and the build it is of.
    of: Option<(&'static str, String)>,
    card: Option<Pick>,
    now: Option<Arc<Try>>,
    /// (Worked out beside the interface: each of its cards.)
    all: Arc<OnceLock<Vec<(usize, Try)>>>,
    pub at: f32,
    glide: Option<(f32, f32, f64)>,
    playing: bool,
    rests: f32,
    lists: Vec<Shown>,
    drawn: Option<(String, FieldSurface)>,
}

impl Wet {
    pub fn up(&self) -> bool {
        self.now.as_ref().is_some_and(|n| n.plays())
    }
    pub fn now(&self) -> Option<Arc<Try>> {
        self.now.clone().filter(|_| self.of.is_some())
    }
    fn set(&mut self, at: f32) {
        (self.at, self.glide, self.playing) = (at, None, false);
    }
    /// The water as it is then, to draw.
    pub fn surface(&mut self, device: &eframe::wgpu::Device, b: &Build, k: f32) -> Option<FieldSurface> {
        let n = self.now()?;
        let key = format!("{:p} {} {}", Arc::as_ptr(&n), self.at, (k * 40.).round());
        if self.drawn.as_ref().is_none_or(|d| d.0 != key) {
            let tris = body(&n, self.at);
            // (In a blue part it is paler, to be told from it.)
            let own = b.part(n.part).and_then(|p| p.color).unwrap_or(crate::models::DEFAULT_COLOR);
            let blue = own.b() as i32 > own.r() as i32 + 70 && own.b() as i32 > own.g() as i32 + 20;
            let ink = if blue { Color32::from_rgb(0xb4, 0xe2, 0xff) } else { Color32::from_rgb(0x2f, 0x8f, 0xe6) };
            let s = FieldSurface::new_clear(device, tris.into_iter().flatten().map(|v| (v, Vec3::ZERO, ink)), (k * 40.).round() / 40.);
            self.drawn = Some((key, s));
        }
        self.drawn.as_ref().map(|d| d.1.clone())
    }
}

fn cards(p: &Tested) -> Vec<Row> {
    p.blocks.iter().filter(|x| x.title == tested::WATER).flat_map(|x| x.rows.clone()).collect()
}

/// Keep the water to what the page is about, and on its way.
pub(super) fn step(sim: &mut Sim, b: &Arc<Build>, found: &[tested::Found], ctx: &egui::Context, now: f64) {
    let page = sim.page.part().filter(|_| sim.page.group() == Some(answers::Group::Water) && !b.partial && b.errors == 0);
    let p = page.and_then(|part| found.iter().find(|f| f.group == answers::Group::Water)?.parts.iter().find(|p| p.part == part));
    let Some(p) = p.filter(|p| !cards(p).is_empty()) else {
        if sim.wet.of.is_some() {
            sim.wet.of = None;
            sim.spots.clear();
        }
        return;
    };
    let of = Some((p.part, format!("{} {:?}", b.revision, sim.build)));
    let all = cards(p);
    if sim.wet.of != of {
        let same = sim.wet.of.as_ref().is_some_and(|o| o.0 == p.part);
        let lists = std::mem::take(&mut sim.wet).lists;
        sim.wet = Wet { of, lists: if same { lists } else { vec![] }, ..Default::default() };
        sim.spots.clear();
        let (to, b, ctx) = (sim.wet.all.clone(), b.clone(), ctx.clone());
        let asks: Vec<usize> = all.iter().filter_map(|r| if let Pick::Check(k) = r.pick { Some(k) } else { None }).collect();
        std::thread::spawn(move || {
            let _ = to.set(asks.into_iter().filter_map(|k| Some((k, Try::of(&b, &b.checks[k])?))).collect());
            ctx.request_repaint();
        });
    }
    if sim.wet.all.get().is_none() {
        return;
    }
    let asked = sim.wants_card.take().and_then(|n| all.get(n)).map(|r| r.pick);
    if sim.wet.card.is_none() || asked.is_some() {
        show(sim, b, asked.or(all.first().map(|r| r.pick)).unwrap_or(Pick::None), now);
    }
    let Some(n) = sim.wet.now.clone() else { return };
    let dt = ctx.input(|i| i.stable_dt).min(0.05);
    let s = &mut sim.wet;
    if let Some((from, to, since)) = s.glide {
        let k = widgets::play(ctx, since, 0.25, 1.4, widgets::cubic_in_out);
        s.at = from + (to - from) * k;
        if k >= 1. {
            s.glide = None;
        }
    } else if s.playing {
        // (As fast as it goes, where that is not too long to watch.)
        let top = if matches!(n.ask, Ask::Hold(_)) { n.most() } else { n.asked().max(n.stops()) };
        let long = if matches!(n.ask, Ask::Hold(_) | Ask::Keep(_)) { 2.4 } else { top.clamp(1.5, 5.) };
        if s.at < top {
            s.at = (s.at + dt * top / long).min(top);
            s.rests = 0.;
        } else {
            s.rests += dt;
            if s.rests > 1.4 {
                (s.at, s.rests) = (0., 0.);
            }
        }
        ctx.request_repaint();
    }
    if let Some(h) = sim.hold {
        s.set(n.most() * h);
    }
}

fn show(sim: &mut Sim, b: &Build, pick: Pick, now: f64) {
    let s = &mut sim.wet;
    s.card = Some(pick);
    s.now = if let Pick::Check(k) = pick { s.all.get().and_then(|a| a.iter().find(|x| x.0 == k)).map(|x| Arc::new(x.1.clone())) } else { None };
    s.at = 0.;
    s.playing = false;
    if let Some(n) = &s.now {
        s.glide = Some((0., n.asked(), now));
    }
    sim.spots = s.now.as_ref().map(|n| places(b, n).0).unwrap_or_default();
    sim.first_spot(None);
    (sim.selected, sim.fault, sim.callout) = (None, None, None);
    sim.near = false;
    sim.refit = true;
}

/// What a pool is on, as the design has it: "Dish".
fn named(b: &Build, n: &Try, at: Vec3) -> String {
    let (q, t) = n.on.pose;
    let own = q.inverse() * (at - t);
    let name = b.part(n.part).and_then(|p| answers::nearest_face(p, own).and_then(|f| p.faces.get(f as usize))).map(|f| f.feature.clone()).unwrap_or_default();
    if name.chars().count() > 2 { runs::pretty(&name) } else { "Its lowest place".into() }
}

/// The places a card has, and what they are called together.
fn places(b: &Build, n: &Try) -> (Vec<answers::Spot>, &'static str) {
    let spot = |name: String, value: String, at: Vec3| answers::Spot { name, value, share: 0., at, normal: Vec3::Z, node: None, hides: vec![] };
    let on = &n.on;
    let mut pools: Vec<&Pool> = on.pools.iter().collect();
    match n.ask {
        Ask::Hold(_) => {
            pools.sort_by(|a, b| b.full.total_cmp(&a.full));
            pools.retain(|p| p.rim.off.is_some() && p.full > 0.05 * on.total(|p| p.full));
            let of = |p: &&Pool| {
                let own = side(p.rim.way);
                let name = if p.rim.round { "Anywhere round its rim".into() } else if p.rim.under { format!("Opening at the {own}") } else { format!("{} edge", runs::pretty(own)) };
                spot(name, format!("{} mm deep", figures(p.deep().round() as f64)), p.rim.at)
            };
            // (With a hole in it, that is where it goes.)
            let holes: Vec<answers::Spot> = pools.iter().flat_map(|p| &p.holes).take(4).map(|h| spot(hole(h), String::new(), h.at)).collect();
            if n.bad && !holes.is_empty() { (holes, OUT) } else { (pools.iter().take(3).map(of).collect(), OVER) }
        }
        Ask::Drain(_) if n.has.is_finite() => (pools.iter().flat_map(|p| &p.holes).take(4).map(|h| spot(hole(h), String::new(), h.at)).collect(), OUT),
        _ => {
            let own = |p: &Pool| if let Ask::Keep(_) = n.ask { p.holds(on.cell) } else { p.left };
            // (Together what the card says.)
            let all = on.total(own);
            let k = if n.has.is_finite() && !matches!(n.ask, Ask::Drain(_)) && all > 0. { 1000. * n.has / all } else { 1. };
            let keeps = |p: &Pool| k * own(p);
            pools.sort_by(|a, b| keeps(b).total_cmp(&keeps(a)));
            let of = |p: &&Pool| {
                let end = n.height(p, if let Ask::Keep(_) = n.ask { n.has } else { n.stops() });
                let wet: Vec<(Vec2, f32)> = p.cells.iter().filter(|c| end(c) - c.base > FILM).map(|c| (on.xy(c.x as usize, c.y as usize), end(c).min(c.top))).collect();
                let mid = wet.iter().map(|w| w.0).sum::<Vec2>() / wet.len().max(1) as f32;
                let at = wet.iter().min_by(|a, b| a.0.distance(mid).total_cmp(&b.0.distance(mid))).map_or(p.lowest, |w| w.0.extend(w.1));
                spot(named(b, n, p.lowest), ml(keeps(p) / 1000.), at)
            };
            // (What is left where it all but dries is no place to show.)
            (pools.iter().filter(|p| keeps(p) > 50.).take(3).map(of).collect(), STAYS)
        }
    }
}

fn hole(h: &Hole) -> String {
    format!("{} mm hole", figures(((h.wide * 10.).round() / 10.) as f64))
}

/// What goes under a card.
fn lists(b: &Build, row: &Row, n: &Try, all: &[Try], spots: &[answers::Spot]) -> Vec<List> {
    let mut out = vec![];
    let mut add = |title: &'static str, rows: Vec<Row>| {
        if !rows.is_empty() {
            out.push(List { title, most: None, first: rows.len(), rows });
        }
    };
    let title = places(b, n).1;
    let words = |s: &answers::Spot| match title {
        OVER => "How deep it is when water runs over.".to_string(),
        STAYS => {
            let on = &n.on;
            let end = if let Ask::Keep(_) = n.ask { n.has } else { n.stops() };
            let deep = on.pools.iter().filter(|p| named(b, n, p.lowest) == s.name).map(|p| { let h = n.height(p, end); p.cells.iter().map(|c| h(c).min(c.top) - c.base).fold(0., f32::max) }).fold(0., f32::max);
            format!("Up to {} mm deep.", figures(((deep * 10.).round() / 10.) as f64))
        }
        _ => String::new(),
    };
    add(title, spots.iter().enumerate().map(|(i, s)| Row { pick: Pick::Spot(i), ..Row::plain(&s.name, s.value.clone(), if s.value.is_empty() { How::Plain } else { row.how }) }.under(words(s))).collect());
    if n.bad {
        add(vibration::FIX, cure(n, all).into_iter().map(|(name, words)| Row::plain(&name, String::new(), How::ToFix).under(words)).collect());
    }
    out
}

pub(super) fn page(ui: &mut Ui, t: &Theme, sim: &mut Sim, frame: &Frame<'_>, p: &Tested, a: &answers::Answer) {
    let b = frame.build;
    let cards = cards(p);
    if !cards.is_empty()
        && let Some(pick) = parts::load_cards(ui, t, &cards, sim.wet.card.or(cards.first().map(|r| r.pick)))
        && sim.wet.card != Some(pick)
    {
        show(sim, b, pick, widgets::now(ui));
        ui.ctx().request_repaint();
    }
    let on = sim.wet.card.and_then(|c| cards.iter().find(|r| r.pick == c));
    if let (Some(row), Some(n)) = (on, sim.wet.now()) {
        let all: Vec<Try> = sim.wet.all.get().map(|a| a.iter().map(|x| x.1.clone()).collect()).unwrap_or_default();
        let lists = lists(b, row, &n, &all, &sim.spots);
        let same = !sim.wet.lists.is_empty();
        vibration::put(&mut sim.wet.lists, lists, None, same);
    }
    let seen = sim.wet.lists.clone();
    vibration::shown(ui, t, sim, p.part, &seen);
    for x in p.blocks.iter().filter(|x| x.title != tested::WATER) {
        parts::block(ui, t, sim, frame, a, x, false);
    }
    if !cards.is_empty() {
        rest(ui, t, sim, b, p.part);
    }
}

fn rest(ui: &mut Ui, t: &Theme, sim: &mut Sim, b: &Build, part: &str) {
    ui.add_space(9.);
    let now = sim.wet.now();
    let runs = now.as_ref().is_some_and(|n| matches!(n.ask, Ask::Leave(_) | Ask::Drain(_)));
    if section(ui, t, "Assumptions", sim.assume_open) {
        sim.assume_open = !sim.assume_open;
    }
    reveal(ui, "assumptions", sim.assume_open, |ui| {
        if let Some(n) = &now {
            fact_with(ui, t, Some(icons::LAYERS), "Stands", if n.on.stands { "On the table" } else { "Held up, off the table" }, 0.);
        }
        strength::made(ui, t, b, part);
        ui.add_space(8.);
        let own = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        if runs {
            tags(ui, t, "Counted", &own(&["Water clinging in small holes"]));
            ui.add_space(10.);
        }
        let mut not = own(if runs { &["Dirt in the holes", "Drying"] } else { &["Splashing", "Bulging over the rim"] });
        // (A print may leak between its layers.)
        if b.prints.iter().any(|p| p.part == part) {
            not.push("Leaks between layers".into());
        }
        tags(ui, t, "Not counted", &not);
        ui.add_space(14.);
    });
    if section(ui, t, "Simulation details", sim.solver_open) {
        sim.solver_open = !sim.solver_open;
    }
    reveal(ui, "solver", sim.solver_open, |ui| {
        fact(ui, t, None, "Method", if runs { "Flow through its holes" } else { "Filled from its lowest place" });
        if let Some(n) = &now {
            fact(ui, t, None, "Grid", &format!("{} mm", figures(((n.on.cell * 100.).round() / 100.) as f64)));
        }
        ui.add_space(8.);
    });
}

// ---------------------------------------------------------------- in the view

/// The top of the water as it is then, with what runs over or out.
fn body(n: &Try, v: f32) -> Vec<[Vec3; 3]> {
    let on = &n.on;
    let (nx, ny) = (on.nx, (on.column.len() - 1) / on.nx);
    let mut out = vec![];
    let quad = |out: &mut Vec<[Vec3; 3]>, a: Vec3, b: Vec3, c: Vec3, d: Vec3| out.extend([[a, b, c], [a, c, d]]);
    for p in &on.pools {
        let high = n.height(p, v);
        let mut top = vec![f32::NAN; nx * ny];
        for c in &p.cells {
            let z = high(c);
            // (Up against what is over it there is no top to see.)
            if z > c.base + 0.02 && z < c.top {
                let k = c.y as usize * nx + c.x as usize;
                top[k] = top[k].max(z);
            }
        }
        // On into the walls round it, for no gap between.
        let mut more = vec![];
        for k in (0..nx * ny).filter(|k| top[*k].is_nan()) {
            let (x, y) = ((k % nx) as i64, (k / nx) as i64);
            let at = |x: i64, y: i64| (x >= 0 && y >= 0 && x < nx as i64 && y < ny as i64).then(|| y as usize * nx + x as usize);
            let z = [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)].into_iter().find_map(|(i, j)| {
                let z = top[at(x + i, y + j)?];
                let past = at(x - i, y - j)?;
                (!z.is_nan() && on.solid(k, z) && on.solid(past, z)).then_some(z)
            });
            more.extend(z.map(|z| (k, z)));
        }
        more.into_iter().for_each(|(k, z)| top[k] = z);
        let half = on.cell / 2.;
        for y in 0..ny {
            let mut x = 0;
            while x < nx {
                let z = top[y * nx + x];
                if z.is_nan() {
                    x += 1;
                    continue;
                }
                let from = x;
                while x < nx && (top[y * nx + x] - z).abs() < 1e-3 {
                    x += 1;
                }
                let (a, b) = (on.xy(from, y) - half, on.xy(x - 1, y) + half);
                // (A hair down, so that it does not fight with a rim it is level with.)
                let z = z - 0.05;
                quad(&mut out, a.extend(z), Vec3::new(b.x, a.y, z), b.extend(z), Vec3::new(a.x, b.y, z));
            }
        }
        let size = (on.hi - on.lo).truncate().max_element();
        let all = on.total(|p| p.holds(on.cell)) / 1000.;
        if let (Ask::Hold(_), Some(off)) = (n.ask, p.rim.off)
            && v > 1.001 * all
            && p.holes.is_empty()
        {
            // Over its rim, and down.
            let way = p.rim.way;
            let wide = way.perp().extend(0.) * (0.035 * size).clamp(1.5, 8.) * ((v / all - 1.) * 12.).clamp(0.2, 1.);
            let a = (p.rim.at.truncate() - way * on.cell * 2.).extend(p.level + 0.12);
            let out_there = off.truncate() + way * (1.2 * on.cell + 0.4);
            let b = out_there.extend(p.level + 0.12);
            let c = out_there.extend(on.lo.z);
            quad(&mut out, a - wide, a + wide, b + wide, b - wide);
            quad(&mut out, b - wide, b + wide, c + wide, c - wide);
        }
        if !matches!(n.ask, Ask::Hold(_) | Ask::Keep(_)) {
            for h in &p.holes {
                let over = p.after(v) - h.at.z - CLINGS / h.wide;
                if over < 0.02 {
                    continue;
                }
                let r = 0.4 * h.wide * (over / 1.5).clamp(0.25, 1.);
                let foot = if on.stands { on.lo.z } else { on.lo.z - 0.25 * size };
                let round: Vec<Vec3> = (0..12).map(|i| (i as f32 / 12. * std::f32::consts::TAU).sin_cos()).map(|(s, c)| Vec3::new(h.at.x + r * c, h.at.y + r * s, h.at.z)).collect();
                for i in 0..12 {
                    let (a, b) = (round[i], round[(i + 1) % 12]);
                    // (Only the near side of it, as it is not sorted.)
                    if a.y + b.y < 2. * h.at.y {
                        quad(&mut out, a, b, b.with_z(foot), a.with_z(foot));
                    }
                }
            }
        }
    }
    out
}

/// Its slider under the model: how much is poured in, or how long it has been running out.
pub(super) fn player(ui: &mut Ui, t: &Theme, sim: &mut Sim, free: Rect, k: f32) {
    let Some(n) = sim.wet.now.clone() else { return };
    let most = n.most();
    let from = n.from() / most;
    let marks: Vec<(f32, f32)> = if from < 1. { vec![(from, 1.)] } else { vec![] };
    let warn = sim.wet.at > n.from() * 1.0001 || matches!(n.ask, Ask::Leave(_)) && sim.wet.at >= n.from();
    let tip = if matches!(n.ask, Ask::Hold(_) | Ask::Keep(_)) { "Fill it" } else { "Let it run out" };
    let look = crate::slider::Look { marks: &marks, mark: crate::slider::AMBER, free: Some((0., t.ok)), ..Default::default() };
    let got = viewport::playing(ui, t, free, k, viewport::Player { playing: sim.wet.playing, tip, said: n.say(sim.wet.at), warn, room: 84., at: sim.wet.at / most, look });
    if got.pressed {
        let on = !sim.wet.playing;
        if on && sim.wet.at >= 0.98 * n.asked() {
            sim.wet.at = 0.;
        }
        (sim.wet.glide, sim.wet.playing, sim.wet.rests) = (None, on, 0.);
        ui.ctx().request_repaint();
    }
    if let Some(at) = got.moved {
        sim.wet.set(at * most);
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn build(parts: &str) -> Build {
        let b = crate::real::test(&format!("design d \"d\"\nprinter {{ nozzle: 0.4 mm, layer: 0.2 mm, material: PETG }}\n{parts}"), std::path::Path::new("design.weave"), &[]);
        assert_eq!(b.errors, 0, "{:?}", b.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        b
    }
    fn tries(b: &Build) -> Vec<Try> {
        b.checks.iter().map(|c| Try::of(b, c).unwrap_or_else(|| panic!("{}: {}", c.text, c.detail))).collect()
    }
    fn fixes(b: &Build) -> Vec<String> {
        let all = tries(b);
        let bad = all.iter().find(|t| t.bad).expect("one that fails");
        cure(bad, &all).into_iter().map(|c| c.0).collect()
    }
    fn number(s: &str) -> f64 {
        s.split(|c: char| !c.is_ascii_digit() && c != '.').find_map(|w| w.parse().ok()).unwrap_or_else(|| panic!("{s}"))
    }
    /// A round tray on feet, so deep, with a hole and a floor that slopes to it.
    fn tray(deep: f64, hole: f64, slope: f64, feet: f64, checks: &str) -> Build {
        let mut s = format!("part tray {{ b = cylinder(d: 70, h: {}) at {{x: 0, y: 0, z: {feet}}}\n room = cut hole(d: 60, depth: {deep}) on b.top\n", deep + 10.);
        if slope > 0. {
            let h = (30. - hole / 2.) * slope.to_radians().tan();
            s += &format!(" fall = cut cone(d1: {hole}, d2: 60, h: {h}) at {{x: 0, y: 0, z: {}}}\n", feet + 10. - h);
        }
        if hole > 0. {
            s += &format!(" out = cut cylinder(d: {hole}, h: 12) at {{x: 0, y: 0, z: {}}}\n", feet - 1.);
        }
        if feet > 0. {
            s += &format!(" legs = add cylinder(d: 8, h: {feet}) on b.bottom at {{x: 26, y: 0}}, {{x: -26, y: 0}}, {{x: 0, y: 26}}, {{x: 0, y: -26}}\n");
        }
        build(&format!("{s}}}\n{checks}"))
    }
    fn passes(b: &Build) {
        assert!(b.checks.iter().all(|c| c.pass == Some(true)), "{:?}", b.checks.iter().map(|c| (&c.text, &c.detail)).collect::<Vec<_>>());
    }

    #[test]
    fn the_water_shown_is_the_builds() {
        let b = tray(12., 8., 0., 5., "check water_left(tray) <= 1 ml\ncheck drain_time(tray) <= 30 s\n");
        for t in tries(&b) {
            let left = t.on.total(|p| p.left) / 1000.;
            assert!(matches!(t.ask, Ask::Leave(_) if (left - t.has).abs() < 0.05 * t.has) || matches!(t.ask, Ask::Drain(_) if (t.stops() - t.has).abs() < 0.1), "{:?} {} {left}", t.ask, t.has);
            // (What is drawn at the end is what stays.)
            let p = &t.on.pools[0];
            let end = p.volume(t.on.cell, t.height(p, t.stops())) / 1000.;
            assert!((end - left).abs() < 0.05 * left, "{end} {left}");
            assert!(p.after(0.) > p.after(t.stops() / 2.) && p.after(t.stops() / 2.) > p.after(t.stops()));
        }
        let b = tray(20., 0., 0., 0., "check water_held(tray) >= 100 ml\n");
        let t = &tries(&b)[0];
        let p = &t.on.pools[0];
        assert!((p.holds(t.on.cell) / 1000. - t.has).abs() < 0.01 * t.has, "{} {}", p.holds(t.on.cell), t.has);
        let half = p.volume(t.on.cell, t.height(p, t.has / 2.)) / 1000.;
        assert!((half - t.has / 2.).abs() < 0.01 * t.has, "{half}");
        assert!(p.rim.round && !p.rim.under);
    }

    #[test]
    fn each_fix_makes_it_pass() {
        // Too shallow.
        let ask = "check water_held(tray) >= 90 ml\n";
        let f = fixes(&tray(20., 0., 0., 0., ask));
        assert!(f.len() == 1 && f[0].ends_with("mm deep"), "{f:?}");
        passes(&tray(number(&f[0]), 0., 0., 0., ask));
        // Tipped too far.
        let cup = |wall: f64| {
            build(&format!("part stand {{ b = box(120, 80, h: 6) at {{x: 0, y: 0, z: 0}} }}\npart cup {{ b = box(50, 40, h: {}) at {{x: -18, y: 0, z: 50}}\n room = cut pocket(inset: 3, depth: {}) on b.top }}\nassembly {{\n cup hinge +y at {{x: -44, y: 0, z: 55}} range [0, 60]\n}}\ncheck water_held(cup, pose: \"cup=30\") >= 30 ml\n", 34. + wall, 30. + wall))
        };
        let f = fixes(&cup(0.));
        assert!(f.len() == 1 && f[0].starts_with("Make its walls"), "{f:?}");
        passes(&cup(number(&f[0])));
        // A leak.
        assert_eq!(fixes(&tray(40., 9., 0., 5., ask)), ["Close the hole in its floor"]);
        passes(&tray(40., 0., 0., 5., ask));
        // Too small a hole.
        for (deep, hole, ask) in [(12., 3., "check drain_time(tray) <= 10 s\n"), (60., 8., "check drain_time(tray) <= 3 s\n")] {
            let f = fixes(&tray(deep, hole, 0., 5., ask));
            assert!(f.len() == 1 && f[0].starts_with("Make the hole"), "{f:?}");
            passes(&tray(deep, number(&f[0]), 0., 5., ask));
        }
        // A flat floor, with a hole or none.
        let ask = "check water_left(tray) <= 1 ml\ncheck drain_time(tray) <= 30 s\n";
        for (hole, feet) in [(8., 5.), (0., 0.)] {
            let f = fixes(&tray(12., hole, 0., feet, ask));
            assert_eq!(f.iter().any(|f| f == "Raise it on feet"), feet == 0., "{f:?}");
            let wide = f.iter().find(|f| f.starts_with("Make the hole") || f.starts_with("Put a")).map_or(hole, |f| number(f));
            let slope = number(f.iter().find(|f| f.starts_with("Slope")).unwrap());
            passes(&tray(12., wide, slope, 5., ask));
        }
        // Less than ever stays over a hole.
        let ask = "check water_left(tray) <= 0.1 ml\n";
        assert_eq!(fixes(&tray(12., 8., 0., 5., ask)), ["Slope its floor out over an open side"]);
        passes(&build(&format!("part tray {{ b = box(60, 40, h: 20)\n room = cut loft(rect(30, 16), rect(30, 30), at: [0, 60], ruled: true) at {{x: -25, y: 0, z: 22}} along +x }}\n{ask}")));
        // Shut by the table.
        let ask = "check water_left(tray) <= 12 ml\n";
        assert_eq!(fixes(&tray(12., 8., 0., 0., ask)), ["Raise it on feet"]);
        passes(&tray(12., 8., 0., 5., ask));
    }

    #[test]
    fn the_low_side_and_each_pool_are_found() {
        let b = build("part tray { b = box(70, 50, h: 24)\n room = cut pocket(inset: 3, depth: 20) on b.top\n lip = cut box(20, 10, h: 12) at {x: 0, y: -22, z: 14} }\npart two { b = box(90, 50, h: 24) at {x: 100, y: 0, z: 0}\n big = cut box(50, 44, h: 20) at {x: 83, y: 0, z: 4}\n small = cut box(28, 44, h: 12) at {x: 128, y: 0, z: 12} }\npart plate { b = box(50, 50, h: 6) at {x: 0, y: 80, z: 0} }\ncheck water_held(tray) >= 40 ml\ncheck water_held(two) <= 5 ml\ncheck water_held(plate) <= 1 ml\ncheck drain_time(plate) <= 5 s\n");
        let t = tries(&b);
        let (low, title) = places(&b, &t[0]);
        assert_eq!((low[0].name.as_str(), low[0].value.as_str(), title), ("Front edge", "10 mm deep", OVER));
        assert!(low[0].at.x.abs() < 1.5 && (low[0].at.z - 14.).abs() < 0.2, "{}", low[0].at);
        let (pools, title) = places(&b, &t[1]);
        assert_eq!((pools.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), title), (vec!["Big", "Small"], STAYS));
        let f = cure(&t[1], &t);
        assert!(f[0].0.ends_with("mm hole in each pool") && f[1].0.starts_with("Slope each floor"), "{f:?}");
        // (There is nothing to play on what holds none.)
        assert!(!t[2].plays() && !t[3].plays() && places(&b, &t[2]).0.is_empty());
    }

    #[test]
    fn a_result_is_read_in_ml_and_seconds() {
        assert_eq!(has("water_held(x) is 39123 mm³ (39.1 ml), up to"), Some(39.123));
        assert_eq!(has("drain_time is 3.3 s (basin 1"), Some(3.3));
        assert_eq!(has("drain_time is never: it never empties"), Some(f32::INFINITY));
        assert_eq!((ml(67.1), ml(1250.), lasts(3.3), lasts(14.2), lasts(600.)), ("67.1 ml".into(), "1.25 L".into(), "3.3 s".into(), "14 s".into(), "10 min".into()));
    }
}
