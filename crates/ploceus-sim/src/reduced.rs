//! Fast reduced models: beams, plates, shells and curved beams found from simple geometric
//! descriptions (arms, ribs, walls, hooks). Each returns deflection, stress and where they peak
//! in microseconds to a millisecond, with the assumptions it made, ready for the digest.
//!
//! Units: mm, N, MPa (N/mm²), N·mm. Loads in a beam act along the section depth `h` (the
//! bending direction); positive force means positive deflection.
//!
//! Sources: Euler-Bernoulli / Timoshenko beam theory (Timoshenko & Gere, "Mechanics of
//! Materials"; Przemieniecki's shear-deformable beam element), Roark's "Formulas for Stress and
//! Strain" (plates, Table 11.4; shells, Table 13.1), Timoshenko & Woinowsky-Krieger "Theory of
//! Plates and Shells" (Navier series), Winkler-Bach curved-beam theory (Shigley, "Mechanical
//! Engineering Design", §3-18).

use ploceus_geom::math::Math;
use crate::material::PrintFrame;
use ploceus_geom::{Vec2, Vec3, v2};
use std::f64::consts::PI;

// ---------------------------------------------------------------------------------------------
// Sections

/// A beam cross-section. `h` is the depth in the bending direction, `w` the width across it.
#[derive(Clone, Debug, PartialEq)]
pub enum Section {
    Rect { w: f64, h: f64 },
    Circle { d: f64 },
    Tube { od: f64, id: f64 },
    /// Rectangular hollow section with wall `t`.
    RectTube { w: f64, h: f64, t: f64 },
    /// I (or H) section: flange width `w`, overall depth `h`, flange thickness `tf`, web `tw`.
    IBeam { w: f64, h: f64, tf: f64, tw: f64 },
    /// Any section by its properties: area, second moment about the bending axis, distance from
    /// the neutral axis to the extreme fibre.
    General { area: f64, i: f64, c: f64 },
}

impl Section {
    pub fn area(&self) -> f64 {
        match *self {
            Section::Rect { w, h } => w * h,
            Section::Circle { d } => PI * d * d / 4.0,
            Section::Tube { od, id } => PI * (od * od - id * id) / 4.0,
            Section::RectTube { w, h, t } => w * h - (w - 2.0 * t) * (h - 2.0 * t),
            Section::IBeam { w, h, tf, tw } => 2.0 * w * tf + (h - 2.0 * tf) * tw,
            Section::General { area, .. } => area,
        }
    }

    /// Second moment of area about the bending (neutral) axis, mm⁴.
    pub fn i(&self) -> f64 {
        match *self {
            Section::Rect { w, h } => w * h.powi(3) / 12.0,
            Section::Circle { d } => PI * d.powi(4) / 64.0,
            Section::Tube { od, id } => PI * (od.powi(4) - id.powi(4)) / 64.0,
            Section::RectTube { w, h, t } => (w * h.powi(3) - (w - 2.0 * t) * (h - 2.0 * t).powi(3)) / 12.0,
            Section::IBeam { w, h, tf, tw } => (w * h.powi(3) - (w - tw) * (h - 2.0 * tf).powi(3)) / 12.0,
            Section::General { i, .. } => i,
        }
    }

    /// Distance from the neutral axis to the extreme fibre, mm.
    pub fn c(&self) -> f64 {
        match *self {
            Section::Rect { h, .. } | Section::RectTube { h, .. } | Section::IBeam { h, .. } => h / 2.0,
            Section::Circle { d } => d / 2.0,
            Section::Tube { od, .. } => od / 2.0,
            Section::General { c, .. } => c,
        }
    }

    /// Depth in the bending direction (2c).
    pub fn depth(&self) -> f64 {
        2.0 * self.c()
    }

    /// Elastic section modulus I/c, mm³.
    pub fn modulus(&self) -> f64 {
        self.i() / self.c()
    }

    /// Peak transverse shear stress is `shear_peak_factor · V / A`.
    pub fn shear_peak_factor(&self) -> f64 {
        match *self {
            Section::Rect { .. } | Section::General { .. } => 1.5,
            Section::Circle { .. } => 4.0 / 3.0,
            Section::Tube { .. } => 2.0,
            Section::RectTube { h, t, .. } => self.area() / (2.0 * t * h),
            Section::IBeam { h, tw, .. } => self.area() / (tw * h),
        }
    }

    /// Timoshenko shear coefficient κ (shear area = κ·A).
    pub fn shear_coefficient(&self) -> f64 {
        match *self {
            Section::Rect { .. } | Section::General { .. } => 5.0 / 6.0,
            Section::Circle { .. } => 0.9,
            Section::Tube { .. } => 0.5,
            Section::RectTube { h, t, .. } => (2.0 * t * h / self.area()).min(1.0),
            Section::IBeam { h, tw, .. } => (tw * h / self.area()).min(1.0),
        }
    }

    /// Linear blend towards `other` (same kind of section), for tapered arms.
    pub fn lerp(&self, other: &Section, t: f64) -> Option<Section> {
        let l = |a: f64, b: f64| a + (b - a) * t;
        Some(match (self, other) {
            (Section::Rect { w, h }, Section::Rect { w: w2, h: h2 }) => Section::Rect { w: l(*w, *w2), h: l(*h, *h2) },
            (Section::Circle { d }, Section::Circle { d: d2 }) => Section::Circle { d: l(*d, *d2) },
            (Section::Tube { od, id }, Section::Tube { od: o2, id: i2 }) => Section::Tube { od: l(*od, *o2), id: l(*id, *i2) },
            (Section::RectTube { w, h, t: tt }, Section::RectTube { w: w2, h: h2, t: t2 }) => {
                Section::RectTube { w: l(*w, *w2), h: l(*h, *h2), t: l(*tt, *t2) }
            }
            (Section::IBeam { w, h, tf, tw }, Section::IBeam { w: w2, h: h2, tf: f2, tw: b2 }) => {
                Section::IBeam { w: l(*w, *w2), h: l(*h, *h2), tf: l(*tf, *f2), tw: l(*tw, *b2) }
            }
            (Section::General { area, i, c }, Section::General { area: a2, i: i2, c: c2 }) => {
                Section::General { area: l(*area, *a2), i: l(*i, *i2), c: l(*c, *c2) }
            }
            _ => return None,
        })
    }

    /// Short description for the digest, e.g. "rect 6 × 3 mm".
    pub fn describe(&self) -> String {
        match *self {
            Section::Rect { w, h } => format!("rect {} wide × {} deep", g(w), g(h)),
            Section::Circle { d } => format!("round ⌀{}", g(d)),
            Section::Tube { od, id } => format!("tube ⌀{}/⌀{}", g(od), g(id)),
            Section::RectTube { w, h, t } => format!("box {} × {} wall {}", g(w), g(h), g(t)),
            Section::IBeam { w, h, tf, tw } => format!("I {} × {} (flange {}, web {})", g(w), g(h), g(tf), g(tw)),
            Section::General { area, i, .. } => format!("section A {} mm², I {} mm⁴", g(area), g(i)),
        }
    }

    fn validate(&self) -> Result<(), String> {
        let ok = match *self {
            Section::Rect { w, h } => w > 0.0 && h > 0.0,
            Section::Circle { d } => d > 0.0,
            Section::Tube { od, id } => od > id && id >= 0.0,
            Section::RectTube { w, h, t } => t > 0.0 && 2.0 * t < w && 2.0 * t < h,
            Section::IBeam { w, h, tf, tw } => tf > 0.0 && tw > 0.0 && tw <= w && 2.0 * tf < h,
            Section::General { area, i, c } => area > 0.0 && i > 0.0 && c > 0.0,
        };
        if ok { Ok(()) } else { Err(format!("section {} has a non-positive or impossible dimension", self.describe())) }
    }
}

/// Number formatting for the digest: up to 3 significant decimals, no trailing zeros.
pub(crate) fn g(x: f64) -> String {
    let a = x.abs();
    let s = if a >= 100.0 {
        format!("{x:.0}")
    } else if a >= 10.0 {
        format!("{x:.1}")
    } else if a >= 1.0 {
        format!("{x:.2}")
    } else if a == 0.0 {
        return "0".into();
    } else {
        let digits = (-(a.dlog10().floor()) as usize + 2).min(9);
        format!("{x:.digits$}")
    };
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

// ---------------------------------------------------------------------------------------------
// Beams

/// How the beam is held. Position 0 is the root (the fixed end for a cantilever).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    /// Fixed at 0, free at the far end (arms, hooks, snap fingers).
    Cantilever,
    /// Pinned at both ends (a shelf resting on two supports).
    Simple,
    /// Clamped at both ends (a rib between two walls).
    FixedFixed,
    /// Fixed at 0, pinned at the far end.
    Propped,
}

impl Support {
    fn describe(self) -> &'static str {
        match self {
            Support::Cantilever => "cantilever",
            Support::Simple => "simply supported",
            Support::FixedFixed => "fixed both ends",
            Support::Propped => "fixed at 0, pinned at the far end",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Load {
    /// Force (N) at `at` mm from the root.
    Point { at: f64, force: f64 },
    /// Distributed load `w` (N/mm) from `from` to `to` (mm).
    Uniform { w: f64, from: f64, to: f64 },
    /// Couple (N·mm, positive turns +x towards +deflection) at `at`.
    Moment { at: f64, moment: f64 },
}

impl Load {
    /// The beam's own weight as a distributed load, from its area and density (g/cm³).
    pub fn self_weight(section: &Section, density: f64, length: f64) -> Load {
        Load::Uniform { w: section.area() * density * 1e-6 * 9.81, from: 0.0, to: length }
    }
}

#[derive(Clone, Debug)]
pub struct Beam {
    /// Centreline length, mm.
    pub length: f64,
    /// Section at the root (position 0).
    pub section: Section,
    /// Section at the far end, for tapered arms (same kind as `section`).
    pub tip_section: Option<Section>,
    /// Young's modulus along the beam (MPa). Use `PrintFrame::modulus_along(axis)`.
    pub e: f64,
    /// Shear modulus (MPa) for shear deformation; `None` to ignore shear (Euler-Bernoulli).
    pub g: Option<f64>,
    pub support: Support,
    pub loads: Vec<Load>,
}

/// Deflection, stress and where they peak.
#[derive(Clone, Debug)]
pub struct BeamResult {
    /// Largest deflection (mm), in the load direction, and where (mm from the root).
    pub max_deflection: f64,
    pub deflection_at: f64,
    /// Largest bending stress (MPa) and where.
    pub max_stress: f64,
    pub stress_at: f64,
    pub max_moment: f64,
    /// Largest transverse shear stress (MPa).
    pub max_shear_stress: f64,
    /// Reactions at the supports: (position, force N, couple N·mm).
    pub reactions: Vec<(f64, f64, f64)>,
    pub assumptions: Vec<String>,
    pub warnings: Vec<String>,
    nodes: Vec<f64>,
    disp: Vec<f64>,
    label: String,
}

const ELEMENTS: usize = 64;

impl Beam {
    pub fn new(length: f64, section: Section, e: f64, support: Support) -> Beam {
        Beam { length, section, tip_section: None, e, g: None, support, loads: Vec::new() }
    }
    pub fn tapered_to(mut self, tip: Section) -> Beam {
        self.tip_section = Some(tip);
        self
    }
    pub fn with_shear(mut self, g: f64) -> Beam {
        self.g = Some(g);
        self
    }
    pub fn load(mut self, l: Load) -> Beam {
        self.loads.push(l);
        self
    }
    pub fn point(self, at: f64, force: f64) -> Beam {
        self.load(Load::Point { at, force })
    }
    pub fn uniform(self, w: f64) -> Beam {
        let l = self.length;
        self.load(Load::Uniform { w, from: 0.0, to: l })
    }

    /// Section at `x` mm from the root.
    pub fn section_at(&self, x: f64) -> Section {
        match &self.tip_section {
            Some(tip) => self.section.lerp(tip, (x / self.length).clamp(0.0, 1.0)).unwrap_or_else(|| self.section.clone()),
            None => self.section.clone(),
        }
    }

    /// Solve. Exact nodal deflections for prismatic beams (shear-deformable Hermite elements),
    /// moments from statics, about 64 elements: tens of microseconds.
    pub fn solve(&self) -> Result<BeamResult, String> {
        let len = self.length;
        if !(len > 0.0) || !(self.e > 0.0) {
            return Err(format!("beam needs a positive length and modulus (got {} mm, {} MPa)", g(len), g(self.e)));
        }
        self.section.validate()?;
        if let Some(t) = &self.tip_section {
            t.validate()?;
            if self.section.lerp(t, 0.5).is_none() {
                return Err("a tapered beam needs the same kind of section at both ends".into());
            }
        }
        // Nodes: uniform, plus every load position and patch end.
        let mut nodes: Vec<f64> = (0..=ELEMENTS).map(|i| len * i as f64 / ELEMENTS as f64).collect();
        for l in &self.loads {
            match *l {
                Load::Point { at, .. } | Load::Moment { at, .. } => {
                    if !(0.0..=len).contains(&at) {
                        return Err(format!("load at {} mm is off the {} mm beam", g(at), g(len)));
                    }
                    nodes.push(at);
                }
                Load::Uniform { from, to, .. } => {
                    if from < -1e-9 || to > len + 1e-9 || to < from {
                        return Err(format!("distributed load {}..{} mm is off the {} mm beam", g(from), g(to), g(len)));
                    }
                    nodes.push(from.max(0.0));
                    nodes.push(to.min(len));
                }
            }
        }
        nodes.sort_by(f64::total_cmp);
        nodes.dedup_by(|a, b| (*a - *b).abs() < len * 1e-9);
        let nn = nodes.len();
        let ndof = 2 * nn;
        let mut k = Band::new(ndof, 3);
        let mut f = vec![0.0; ndof];
        for el in 0..nn - 1 {
            let (x0, x1) = (nodes[el], nodes[el + 1]);
            let le = x1 - x0;
            let s = self.section_at(0.5 * (x0 + x1));
            let ei = self.e * s.i();
            let phi = match self.g {
                Some(gm) => 12.0 * ei / (s.shear_coefficient() * gm * s.area() * le * le),
                None => 0.0,
            };
            let c = ei / ((1.0 + phi) * le.powi(3));
            let ke = [
                [12.0, 6.0 * le, -12.0, 6.0 * le],
                [6.0 * le, (4.0 + phi) * le * le, -6.0 * le, (2.0 - phi) * le * le],
                [-12.0, -6.0 * le, 12.0, -6.0 * le],
                [6.0 * le, (2.0 - phi) * le * le, -6.0 * le, (4.0 + phi) * le * le],
            ];
            let d = [2 * el, 2 * el + 1, 2 * el + 2, 2 * el + 3];
            for i in 0..4 {
                for j in 0..4 {
                    k.add(d[i], d[j], c * ke[i][j]);
                }
            }
            // Distributed loads on this element: consistent nodal loads.
            for l in &self.loads {
                if let Load::Uniform { w, from, to } = *l
                    && from <= x0 + 1e-12
                    && to >= x1 - 1e-12
                {
                    f[d[0]] += w * le / 2.0;
                    f[d[1]] += w * le * le / 12.0;
                    f[d[2]] += w * le / 2.0;
                    f[d[3]] -= w * le * le / 12.0;
                }
            }
        }
        let node_of = |x: f64| nodes.iter().position(|&n| (n - x).abs() < len * 1e-9).unwrap();
        for l in &self.loads {
            match *l {
                Load::Point { at, force } => f[2 * node_of(at)] += force,
                Load::Moment { at, moment } => f[2 * node_of(at) + 1] += moment,
                Load::Uniform { .. } => {}
            }
        }
        let last = nn - 1;
        let fixed: Vec<usize> = match self.support {
            Support::Cantilever => vec![0, 1],
            Support::Simple => vec![0, 2 * last],
            Support::FixedFixed => vec![0, 1, 2 * last, 2 * last + 1],
            Support::Propped => vec![0, 1, 2 * last],
        };
        let k_full = k.clone();
        for &dof in &fixed {
            k.constrain(dof);
            f[dof] = 0.0;
        }
        let f_applied = {
            let mut fa = f.clone();
            // Restore applied loads at constrained dofs for the reaction calculation.
            for l in &self.loads {
                match *l {
                    Load::Point { at, force } if fixed.contains(&(2 * node_of(at))) => fa[2 * node_of(at)] += force,
                    Load::Moment { at, moment } if fixed.contains(&(2 * node_of(at) + 1)) => fa[2 * node_of(at) + 1] += moment,
                    _ => {}
                }
            }
            fa
        };
        let u = k.solve(f)?;
        // Reactions: K u − F at the constrained dofs (consistent loads from patches included).
        let mut f_cons = f_applied;
        for el in 0..nn - 1 {
            let (x0, x1) = (nodes[el], nodes[el + 1]);
            let le = x1 - x0;
            for l in &self.loads {
                if let Load::Uniform { w, from, to } = *l
                    && from <= x0 + 1e-12
                    && to >= x1 - 1e-12
                {
                    let d = [2 * el, 2 * el + 1, 2 * el + 2, 2 * el + 3];
                    for (i, v) in [w * le / 2.0, w * le * le / 12.0, w * le / 2.0, -w * le * le / 12.0].iter().enumerate() {
                        if fixed.contains(&d[i]) {
                            f_cons[d[i]] += v;
                        }
                    }
                }
            }
        }
        let ku = k_full.mul(&u);
        let mut reactions: Vec<(f64, f64, f64)> = Vec::new();
        for &dof in &fixed {
            let node = dof / 2;
            let r = ku[dof] - f_cons[dof];
            let pos = nodes[node];
            match reactions.iter_mut().find(|(p, _, _)| *p == pos) {
                Some(e) => {
                    if dof % 2 == 0 { e.1 += r } else { e.2 += r }
                }
                None => reactions.push(if dof % 2 == 0 { (pos, r, 0.0) } else { (pos, 0.0, r) }),
            }
        }

        // Internal forces by statics on the left free body.
        let shear_moment = |x: f64| -> (f64, f64) {
            let mut v = 0.0;
            let mut m = 0.0;
            let point = |v: &mut f64, m: &mut f64, xi: f64, fi: f64, ci: f64| {
                if xi <= x + 1e-12 {
                    *v += fi;
                    *m += (x - xi) * fi - ci;
                }
            };
            for &(p, r, c) in &reactions {
                point(&mut v, &mut m, p, r, c);
            }
            for l in &self.loads {
                match *l {
                    Load::Point { at, force } => point(&mut v, &mut m, at, force, 0.0),
                    Load::Moment { at, moment } => point(&mut v, &mut m, at, 0.0, moment),
                    Load::Uniform { w, from, to } => {
                        let b = to.min(x);
                        if b > from {
                            let fw = w * (b - from);
                            v += fw;
                            m += fw * (x - 0.5 * (from + b));
                        }
                    }
                }
            }
            (v, m)
        };
        let mut samples: Vec<f64> = Vec::with_capacity(2 * nn);
        for i in 0..nn {
            samples.push(nodes[i]);
            if i + 1 < nn {
                samples.push(0.5 * (nodes[i] + nodes[i + 1]));
            }
        }
        let (mut max_stress, mut stress_at, mut max_moment, mut max_tau) = (0.0f64, 0.0, 0.0f64, 0.0f64);
        for &x in &samples {
            // Evaluate at the point (loads there included) and just before it, so jumps are seen.
            for xe in [x, x - len * 1e-9] {
                let xe = xe.clamp(0.0, len);
                let (v, m) = shear_moment(xe);
                let s = self.section_at(xe);
                let sig = m.abs() * s.c() / s.i();
                if sig > max_stress + 1e-12 * sig.max(1.0) {
                    max_stress = sig;
                    stress_at = x;
                }
                max_moment = max_moment.max(m.abs());
                max_tau = max_tau.max(s.shear_peak_factor() * v.abs() / s.area());
            }
        }

        let mut res = BeamResult {
            max_deflection: 0.0,
            deflection_at: 0.0,
            max_stress,
            stress_at,
            max_moment,
            max_shear_stress: max_tau,
            reactions,
            assumptions: Vec::new(),
            warnings: Vec::new(),
            nodes,
            disp: u,
            label: String::new(),
        };
        // Peak deflection: nodes plus Hermite samples inside elements.
        let (mut best, mut at) = (0.0f64, 0.0);
        for i in 0..res.nodes.len() - 1 {
            for q in 0..=4 {
                let x = res.nodes[i] + (res.nodes[i + 1] - res.nodes[i]) * q as f64 / 4.0;
                let v = res.deflection_at(x);
                if v.abs() > best.abs() + 1e-15 {
                    best = v;
                    at = x;
                }
            }
        }
        res.max_deflection = best.abs();
        res.deflection_at = at;
        res.label = format!(
            "beam ({}, {} mm, {}{})",
            self.support.describe(),
            g(len),
            self.section.describe(),
            self.tip_section.as_ref().map(|t| format!(" tapering to {}", t.describe())).unwrap_or_default()
        );
        res.assumptions.push("linear elastic, small deflection".into());
        res.assumptions.push(if self.g.is_some() {
            "shear deformation included (Timoshenko)".into()
        } else {
            "plane sections stay plane, shear deformation ignored (Euler-Bernoulli)".into()
        });
        res.assumptions.push("supports ideal (perfectly rigid)".into());
        let depth = self.section.depth();
        if len / depth < 5.0 {
            res.warnings.push(format!(
                "stubby: length {} mm is under 5× the depth {} mm, so beam theory is rough here; check with solid FEA",
                g(len),
                g(depth)
            ));
        } else if len / depth < 10.0 && self.g.is_none() {
            res.warnings.push("length under 10× depth: shear deformation adds a few percent; pass a shear modulus".into());
        }
        if res.max_deflection > 0.1 * len {
            res.warnings.push(format!(
                "large deflection ({} mm on {} mm): linear theory is off past 10% of the length",
                g(res.max_deflection),
                g(len)
            ));
        }
        Ok(res)
    }
}

impl BeamResult {
    /// Deflection (mm, signed in the load direction) at `x` mm from the root, Hermite-interpolated.
    pub fn deflection_at(&self, x: f64) -> f64 {
        let n = &self.nodes;
        let i = match n.iter().position(|&p| p >= x) {
            Some(0) => 0,
            Some(i) => i - 1,
            None => n.len() - 2,
        };
        let (x0, x1) = (n[i], n[i + 1]);
        let le = x1 - x0;
        let s = ((x - x0) / le).clamp(0.0, 1.0);
        let (s2, s3) = (s * s, s * s * s);
        let d = &self.disp;
        (1.0 - 3.0 * s2 + 2.0 * s3) * d[2 * i]
            + le * (s - 2.0 * s2 + s3) * d[2 * i + 1]
            + (3.0 * s2 - 2.0 * s3) * d[2 * i + 2]
            + le * (-s2 + s3) * d[2 * i + 3]
    }

    /// Slope (rad) at a node position nearest `x`.
    pub fn slope_near(&self, x: f64) -> f64 {
        let i = self.nodes.iter().enumerate().min_by(|a, b| (a.1 - x).abs().total_cmp(&(b.1 - x).abs())).unwrap().0;
        self.disp[2 * i + 1]
    }

    /// Strength check of the bending stress against the printed material along the beam axis.
    pub fn safety(&self, frame: &PrintFrame, axis: Vec3) -> Safety {
        let strength = frame.strength_along(axis);
        let yield_ = frame.material.yield_xy * strength / frame.material.tensile_xy;
        let factor = if self.max_stress > 0.0 { yield_ / self.max_stress } else { f64::INFINITY };
        let across = axis.try_normalized().map(|a| a.dot(frame.up).abs()).unwrap_or(0.0);
        let text = format!(
            "safety factor {} against yield ({} MPa {}) at {} mm{}",
            g(factor),
            g(yield_),
            frame.material.name,
            g(self.stress_at),
            if across > 0.7 {
                "; the beam runs across the layers, where the layer bond is weakest: print it lying down".to_string()
            } else {
                String::new()
            }
        );
        Safety { factor, strength: yield_, text }
    }

    /// Digest lines: the facts first, then warnings, then assumptions.
    pub fn facts(&self) -> Vec<String> {
        let mut v = vec![format!(
            "{}: deflection {} mm at {} mm, bending stress {} MPa at {} mm, shear stress {} MPa",
            self.label,
            g(self.max_deflection),
            g(self.deflection_at),
            g(self.max_stress),
            g(self.stress_at),
            g(self.max_shear_stress)
        )];
        v.extend(self.warnings.iter().map(|w| format!("warning: {w}")));
        v.push(format!("assumes {}", self.assumptions.join("; ")));
        v
    }
}

#[derive(Clone, Debug)]
pub struct Safety {
    pub factor: f64,
    /// Yield strength used (MPa), after orientation.
    pub strength: f64,
    pub text: String,
}

/// Symmetric banded matrix stored as full rows of the band (Gaussian elimination without
/// pivoting: the beam stiffness is positive definite once supported).
#[derive(Clone)]
struct Band {
    n: usize,
    bw: usize,
    a: Vec<f64>,
}

impl Band {
    fn new(n: usize, bw: usize) -> Band {
        Band { n, bw, a: vec![0.0; n * (2 * bw + 1)] }
    }
    fn idx(&self, i: usize, j: usize) -> usize {
        i * (2 * self.bw + 1) + (j + self.bw - i)
    }
    fn add(&mut self, i: usize, j: usize, v: f64) {
        let k = self.idx(i, j);
        self.a[k] += v;
    }
    fn get(&self, i: usize, j: usize) -> f64 {
        if j + self.bw < i || j > i + self.bw { 0.0 } else { self.a[self.idx(i, j)] }
    }
    fn constrain(&mut self, d: usize) {
        let diag = self.get(d, d).abs().max(1.0);
        for j in d.saturating_sub(self.bw)..(d + self.bw + 1).min(self.n) {
            let k = self.idx(d, j);
            self.a[k] = 0.0;
            let k = self.idx(j, d);
            self.a[k] = 0.0;
        }
        let k = self.idx(d, d);
        self.a[k] = diag;
    }
    fn mul(&self, x: &[f64]) -> Vec<f64> {
        (0..self.n)
            .map(|i| (i.saturating_sub(self.bw)..(i + self.bw + 1).min(self.n)).map(|j| self.get(i, j) * x[j]).sum())
            .collect()
    }
    fn solve(mut self, mut b: Vec<f64>) -> Result<Vec<f64>, String> {
        let (n, bw) = (self.n, self.bw);
        for k in 0..n {
            let p = self.get(k, k);
            if !(p.abs() > 1e-300) || !p.is_finite() {
                return Err("beam is a mechanism (not held): add a support".into());
            }
            for i in k + 1..(k + bw + 1).min(n) {
                let f = self.get(i, k) / p;
                if f != 0.0 {
                    for j in k..(k + bw + 1).min(n) {
                        let v = self.get(k, j);
                        self.add(i, j, -f * v);
                    }
                    b[i] -= f * b[k];
                }
            }
        }
        let mut x = vec![0.0; n];
        for i in (0..n).rev() {
            let mut s = b[i];
            for j in i + 1..(i + bw + 1).min(n) {
                s -= self.get(i, j) * x[j];
            }
            x[i] = s / self.get(i, i);
        }
        Ok(x)
    }
}

// ---------------------------------------------------------------------------------------------
// Plates

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlateShape {
    /// Rectangle `a` × `b` (mm).
    Rect { a: f64, b: f64 },
    /// Disc of diameter `d` (mm).
    Circle { d: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edges {
    /// All edges simply supported (resting, free to rotate).
    Simple,
    /// All edges clamped (molded into walls).
    Clamped,
}

/// A flat plate under uniform pressure (a lid, a wall, a tank side).
#[derive(Clone, Debug)]
pub struct Plate {
    pub shape: PlateShape,
    pub thickness: f64,
    pub e: f64,
    pub poisson: f64,
    pub edges: Edges,
    /// Uniform pressure (MPa = N/mm²). 1 kPa = 0.001 MPa.
    pub pressure: f64,
}

#[derive(Clone, Debug)]
pub struct PlateResult {
    pub max_deflection: f64,
    pub deflection_where: &'static str,
    pub max_stress: f64,
    pub stress_where: &'static str,
    pub assumptions: Vec<String>,
    pub warnings: Vec<String>,
    label: String,
}

impl PlateResult {
    pub fn facts(&self) -> Vec<String> {
        let mut v = vec![format!(
            "{}: deflection {} mm at the {}, bending stress {} MPa at the {}",
            self.label,
            g(self.max_deflection),
            self.deflection_where,
            g(self.max_stress),
            self.stress_where
        )];
        v.extend(self.warnings.iter().map(|w| format!("warning: {w}")));
        v.push(format!("assumes {}", self.assumptions.join("; ")));
        v
    }
}

// Roark Table 11.4 case 8 (all edges fixed, uniform load), ν = 0.3, indexed by b/a (a ≥ b).
const CLAMPED_B_OVER_A: [f64; 7] = [1.0, 1.0 / 1.2, 1.0 / 1.4, 1.0 / 1.6, 1.0 / 1.8, 0.5, 0.0];
const CLAMPED_BETA_EDGE: [f64; 7] = [0.3078, 0.3834, 0.4356, 0.4680, 0.4872, 0.4974, 0.5000];
const CLAMPED_ALPHA: [f64; 7] = [0.0138, 0.0188, 0.0226, 0.0251, 0.0267, 0.0277, 0.0284];

fn interp_desc(xs: &[f64], ys: &[f64], x: f64) -> f64 {
    for i in 0..xs.len() - 1 {
        if x <= xs[i] && x >= xs[i + 1] {
            let t = (xs[i] - x) / (xs[i] - xs[i + 1]);
            return ys[i] + (ys[i + 1] - ys[i]) * t;
        }
    }
    ys[0]
}

impl Plate {
    fn d(&self) -> f64 {
        self.e * self.thickness.powi(3) / (12.0 * (1.0 - self.poisson * self.poisson))
    }

    pub fn solve(&self) -> Result<PlateResult, String> {
        let (t, q, nu) = (self.thickness, self.pressure, self.poisson);
        if !(t > 0.0 && self.e > 0.0 && (0.0..0.5).contains(&nu)) {
            return Err("plate needs positive thickness and modulus, and Poisson's ratio in [0, 0.5)".into());
        }
        let d = self.d();
        let mut assumptions = vec![
            "linear elastic thin plate (Kirchhoff), uniform pressure".to_string(),
            "small deflection: membrane stiffening ignored".to_string(),
        ];
        let mut warnings = Vec::new();
        let (w, ww, s, sw, span, label) = match self.shape {
            PlateShape::Rect { a, b } => {
                if !(a > 0.0 && b > 0.0) {
                    return Err("plate sides must be positive".into());
                }
                let (a, b) = if a >= b { (a, b) } else { (b, a) };
                match self.edges {
                    Edges::Simple => {
                        // Navier double series at the centre.
                        let (mut w, mut mx, mut my) = (0.0, 0.0, 0.0);
                        let mut m = 1;
                        while m <= 199 {
                            let mut n = 1;
                            while n <= 199 {
                                let (mf, nf) = (m as f64, n as f64);
                                let sgn = if ((m + n) / 2 - 1) % 2 == 0 { 1.0 } else { -1.0 };
                                let den = mf * nf * (mf * mf / (a * a) + nf * nf / (b * b)).powi(2);
                                w += sgn / den;
                                mx += sgn * (mf * mf / (a * a) + nu * nf * nf / (b * b)) / den;
                                my += sgn * (nu * mf * mf / (a * a) + nf * nf / (b * b)) / den;
                                n += 2;
                            }
                            m += 2;
                        }
                        let w = 16.0 * q / (PI.powi(6) * d) * w;
                        let mmax = (16.0 * q / PI.powi(4)) * mx.max(my);
                        assumptions.push("edges simply supported; series solution (Navier)".into());
                        (w, "centre", 6.0 * mmax / (t * t), "centre", b, format!("plate {} × {} × {} mm, edges simply supported", g(a), g(b), g(t)))
                    }
                    Edges::Clamped => {
                        let r = b / a;
                        let alpha = interp_desc(&CLAMPED_B_OVER_A, &CLAMPED_ALPHA, r) * (1.0 - nu * nu) / 0.91;
                        let beta = interp_desc(&CLAMPED_B_OVER_A, &CLAMPED_BETA_EDGE, r);
                        assumptions.push("edges clamped; Roark Table 11.4 coefficients".into());
                        (
                            alpha * q * b.powi(4) / (self.e * t.powi(3)),
                            "centre",
                            beta * q * b * b / (t * t),
                            "middle of the long edges",
                            b,
                            format!("plate {} × {} × {} mm, edges clamped", g(a), g(b), g(t)),
                        )
                    }
                }
            }
            PlateShape::Circle { d: dia } => {
                if !(dia > 0.0) {
                    return Err("plate diameter must be positive".into());
                }
                let r = dia / 2.0;
                match self.edges {
                    Edges::Clamped => (
                        q * r.powi(4) / (64.0 * d),
                        "centre",
                        0.75 * q * r * r / (t * t),
                        "rim",
                        dia,
                        format!("disc ⌀{} × {} mm, rim clamped", g(dia), g(t)),
                    ),
                    Edges::Simple => (
                        (5.0 + nu) * q * r.powi(4) / (64.0 * (1.0 + nu) * d),
                        "centre",
                        3.0 * (3.0 + nu) * q * r * r / (8.0 * t * t),
                        "centre",
                        dia,
                        format!("disc ⌀{} × {} mm, rim simply supported", g(dia), g(t)),
                    ),
                }
            }
        };
        if w > 0.5 * t {
            warnings.push(format!(
                "deflection {} mm is over half the thickness {} mm: the plate stretches like a membrane, so the real deflection and stress are lower than this linear figure",
                g(w),
                g(t)
            ));
        }
        if span / t < 10.0 {
            warnings.push(format!("thick plate (span {} mm under 10× thickness): thin-plate theory is rough here", g(span)));
        }
        Ok(PlateResult { max_deflection: w, deflection_where: ww, max_stress: s, stress_where: sw, assumptions, warnings, label })
    }
}

// ---------------------------------------------------------------------------------------------
// Shells under pressure

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    /// Cylinder with closed ends (a bottle, a tank).
    ClosedCylinder,
    /// Cylinder with open ends (a pipe section, a sleeve).
    OpenCylinder,
    Sphere,
}

/// A thin (or thick) walled cylinder or sphere under internal pressure.
#[derive(Clone, Debug)]
pub struct PressureShell {
    pub kind: ShellKind,
    /// Inner radius, mm.
    pub inner_radius: f64,
    pub wall: f64,
    pub e: f64,
    pub poisson: f64,
    /// Internal gauge pressure, MPa.
    pub pressure: f64,
}

#[derive(Clone, Debug)]
pub struct ShellResult {
    /// Hoop stress at the inner surface (MPa).
    pub hoop_stress: f64,
    /// Axial (meridional) stress (MPa).
    pub axial_stress: f64,
    /// Growth of the mean radius (mm).
    pub radial_growth: f64,
    pub assumptions: Vec<String>,
    label: String,
}

impl ShellResult {
    pub fn max_stress(&self) -> f64 {
        self.hoop_stress.max(self.axial_stress)
    }
    pub fn facts(&self) -> Vec<String> {
        vec![
            format!(
                "{}: hoop stress {} MPa, axial stress {} MPa, radius grows {} mm",
                self.label,
                g(self.hoop_stress),
                g(self.axial_stress),
                g(self.radial_growth)
            ),
            format!("assumes {}", self.assumptions.join("; ")),
        ]
    }
}

impl PressureShell {
    pub fn solve(&self) -> Result<ShellResult, String> {
        let (ri, t, p, e, nu) = (self.inner_radius, self.wall, self.pressure, self.e, self.poisson);
        if !(ri > 0.0 && t > 0.0 && e > 0.0) {
            return Err("shell needs positive radius, wall and modulus".into());
        }
        let ro = ri + t;
        let rm = ri + t / 2.0;
        let thin = rm / t >= 10.0;
        let mut assumptions = vec!["linear elastic, uniform internal pressure, far from ends and openings".to_string()];
        let (hoop, axial, growth) = match self.kind {
            ShellKind::Sphere => {
                if thin {
                    assumptions.push("thin wall: membrane stress pr/2t".into());
                    let s = p * rm / (2.0 * t);
                    (s, s, p * rm * rm * (1.0 - nu) / (2.0 * e * t))
                } else {
                    assumptions.push("thick wall: Lamé solution for a sphere".into());
                    let k3 = ro.powi(3) - ri.powi(3);
                    let s = p * (ro.powi(3) + 2.0 * ri.powi(3)) / (2.0 * k3);
                    let ur = p * ri.powi(3) * rm / (e * k3) * ((1.0 - 2.0 * nu) + (1.0 + nu) * ro.powi(3) / (2.0 * rm.powi(3)));
                    (s, s, ur)
                }
            }
            ShellKind::ClosedCylinder | ShellKind::OpenCylinder => {
                let closed = self.kind == ShellKind::ClosedCylinder;
                if thin {
                    assumptions.push("thin wall: membrane stresses pr/t and pr/2t".into());
                    let h = p * rm / t;
                    let a = if closed { h / 2.0 } else { 0.0 };
                    (h, a, rm / e * (h - nu * a))
                } else {
                    assumptions.push("thick wall: Lamé solution".into());
                    let k = ro * ro - ri * ri;
                    let h = p * (ro * ro + ri * ri) / k;
                    let a = if closed { p * ri * ri / k } else { 0.0 };
                    // Radial displacement at the mean radius.
                    let aa = p * ri * ri / k;
                    let bb = p * ri * ri * ro * ro / k;
                    let sh = aa + bb / (rm * rm);
                    let sr = aa - bb / (rm * rm);
                    (h, a, rm / e * (sh - nu * (sr + a)))
                }
            }
        };
        let label = match self.kind {
            ShellKind::Sphere => format!("sphere r {} wall {} mm at {} MPa", g(ri), g(t), g(p)),
            ShellKind::ClosedCylinder => format!("closed cylinder r {} wall {} mm at {} MPa", g(ri), g(t), g(p)),
            ShellKind::OpenCylinder => format!("open cylinder r {} wall {} mm at {} MPa", g(ri), g(t), g(p)),
        };
        Ok(ShellResult { hoop_stress: hoop, axial_stress: axial, radial_growth: growth, assumptions, label })
    }
}

// ---------------------------------------------------------------------------------------------
// Curved beams and hooks

/// Section of a curved beam, in the plane of curvature. `h` runs radially (inner to outer).
#[derive(Clone, Debug, PartialEq)]
pub enum CurvedSection {
    Rect { b: f64, h: f64 },
    Circle { d: f64 },
    /// Trapezoid: width `bi` at the inner fibre, `bo` at the outer, depth `h` (crane hooks).
    Trapezoid { bi: f64, bo: f64, h: f64 },
}

impl CurvedSection {
    pub fn area(&self) -> f64 {
        match *self {
            CurvedSection::Rect { b, h } => b * h,
            CurvedSection::Circle { d } => PI * d * d / 4.0,
            CurvedSection::Trapezoid { bi, bo, h } => 0.5 * (bi + bo) * h,
        }
    }
    pub fn depth(&self) -> f64 {
        match *self {
            CurvedSection::Rect { h, .. } | CurvedSection::Trapezoid { h, .. } => h,
            CurvedSection::Circle { d } => d,
        }
    }
    /// Distance from the inner fibre to the centroid.
    pub fn centroid_from_inner(&self) -> f64 {
        match *self {
            CurvedSection::Rect { h, .. } => h / 2.0,
            CurvedSection::Circle { d } => d / 2.0,
            CurvedSection::Trapezoid { bi, bo, h } => h * (bi + 2.0 * bo) / (3.0 * (bi + bo)),
        }
    }
    /// Second moment about the centroidal axis (straight-beam value).
    pub fn i(&self) -> f64 {
        match *self {
            CurvedSection::Rect { b, h } => b * h.powi(3) / 12.0,
            CurvedSection::Circle { d } => PI * d.powi(4) / 64.0,
            CurvedSection::Trapezoid { bi, bo, h } => h.powi(3) * (bi * bi + 4.0 * bi * bo + bo * bo) / (36.0 * (bi + bo)),
        }
    }
    /// Radius of the neutral axis for a beam whose inner fibre is at radius `ri` (Shigley
    /// Table 3-4).
    pub fn neutral_radius(&self, ri: f64) -> f64 {
        let ro = ri + self.depth();
        // ln(ro/ri) via ln_1p keeps gently curved beams accurate.
        let ln = (self.depth() / ri).dln_1p();
        match *self {
            CurvedSection::Rect { h, .. } => h / ln,
            CurvedSection::Circle { .. } => (ro.sqrt() + ri.sqrt()).powi(2) / 4.0,
            CurvedSection::Trapezoid { bi, bo, h } => self.area() / ((bi * ro - bo * ri) / h * ln - (bi - bo)),
        }
    }

    /// Distance e from the centroid in to the neutral axis (rc − rn), computed without
    /// cancellation where a closed form allows.
    pub fn neutral_offset(&self, ri: f64) -> f64 {
        let rc = ri + self.centroid_from_inner();
        match *self {
            CurvedSection::Circle { d } => {
                let c = d / 2.0;
                c * c / (2.0 * (rc + (rc * rc - c * c).sqrt()))
            }
            _ => rc - self.neutral_radius(ri),
        }
    }
    fn describe(&self) -> String {
        match *self {
            CurvedSection::Rect { b, h } => format!("rect {} wide × {} deep", g(b), g(h)),
            CurvedSection::Circle { d } => format!("round ⌀{}", g(d)),
            CurvedSection::Trapezoid { bi, bo, h } => format!("trapezoid {}→{} × {} deep", g(bi), g(bo), g(h)),
        }
    }
}

/// Stresses at a curved-beam section carrying an axial force `n` (N, tension positive) and a
/// moment `m` (N·mm, positive when it opens the curve, putting the inner fibre in tension).
#[derive(Clone, Debug, PartialEq)]
pub struct CurvedStress {
    pub inner: f64,
    pub outer: f64,
    /// Straight-beam inner-fibre stress for the same loads (to show the curvature effect).
    pub straight_inner: f64,
    pub neutral_radius: f64,
    /// Distance the neutral axis sits inside the centroid.
    pub e: f64,
}

/// Winkler-Bach curved-beam stresses. `rc` is the centroid radius.
pub fn curved_beam_stress(sec: &CurvedSection, rc: f64, n: f64, m: f64) -> Result<CurvedStress, String> {
    let ri = rc - sec.centroid_from_inner();
    if !(ri > 0.0) {
        return Err(format!("curve radius {} mm is smaller than the section reaches inward", g(rc)));
    }
    let ro = ri + sec.depth();
    let a = sec.area();
    let e = sec.neutral_offset(ri);
    let rn = rc - e;
    let inner = n / a + m * (rn - ri) / (a * e * ri);
    let outer = n / a - m * (ro - rn) / (a * e * ro);
    let straight_inner = n / a + m * sec.centroid_from_inner() / sec.i();
    Ok(CurvedStress { inner, outer, straight_inner, neutral_radius: rn, e })
}

/// Displacement of the last point of a planar centreline (fixed at the first point, bending
/// stiffness `ei` N·mm²) under force `load` (N) at the last point, by the unit-load method
/// (bending only, exact for a polyline: Simpson on each straight piece).
pub fn planar_path_deflection(path: &[Vec2], ei: f64, load: Vec2) -> Vec2 {
    let Some(&end) = path.last() else { return Vec2::ZERO };
    let (mut dx, mut dy) = (0.0, 0.0);
    for w in path.windows(2) {
        let (p0, p1) = (w[0], w[1]);
        let ds = p0.distance(p1);
        let mut acc = |p: Vec2, wgt: f64| {
            let r = end - p;
            // Moment of the load about p, and of unit loads in x and y.
            let mp = r.cross(load);
            let mx = r.cross(v2(1.0, 0.0));
            let my = r.cross(v2(0.0, 1.0));
            dx += wgt * mp * mx;
            dy += wgt * mp * my;
        };
        acc(p0, ds / 6.0);
        acc(p0 + (p1 - p0) * 0.5, 4.0 * ds / 6.0);
        acc(p1, ds / 6.0);
    }
    v2(dx / ei, dy / ei)
}

/// Points on a circular arc (for building centrelines).
pub fn arc_points(center: Vec2, radius: f64, from_angle: f64, to_angle: f64, segments: usize) -> Vec<Vec2> {
    (0..=segments)
        .map(|i| {
            let a = from_angle + (to_angle - from_angle) * i as f64 / segments as f64;
            center + v2(a.dcos(), a.dsin()) * radius
        })
        .collect()
}

/// A J hook: a straight shank hanging down from its mount, then a round bowl. The load hangs
/// at the bottom of the bowl, on a line through the bowl's centre of curvature.
#[derive(Clone, Debug)]
pub struct Hook {
    pub section: CurvedSection,
    /// Radius of the bowl measured to the section centroid, mm.
    pub bowl_radius: f64,
    /// Straight length from the mount to where the bowl starts, mm.
    pub shank: f64,
    /// Modulus along the hook's centreline (MPa).
    pub e: f64,
    /// Hanging load, N.
    pub load: f64,
}

#[derive(Clone, Debug)]
pub struct HookResult {
    /// Peak tensile stress, at the inside of the bowl's side section (MPa).
    pub inner_stress: f64,
    /// Peak compressive stress at the outside of that section (MPa, negative).
    pub outer_stress: f64,
    /// What straight-beam theory would say for the inner fibre: curvature raises it by
    /// `inner_stress / straight_inner`.
    pub straight_inner: f64,
    /// How far the load point sags (mm, downward positive) and swings sideways back under
    /// the shank (mm, positive towards the shank) as the shank bends.
    pub sag: f64,
    pub sway: f64,
    pub assumptions: Vec<String>,
    pub warnings: Vec<String>,
    label: String,
}

impl Hook {
    pub fn solve(&self) -> Result<HookResult, String> {
        let r = self.bowl_radius;
        let p = self.load;
        // Critical section: the bowl's side, level with the centre; arm = r, axial force = p.
        let cs = curved_beam_stress(&self.section, r, p, p * r)?;
        // Centreline: mount at (0, shank), down to (0, 0), bowl centre at (r, 0), around to the
        // bottom (r, −r).
        let mut path = vec![v2(0.0, self.shank)];
        path.extend(arc_points(v2(r, 0.0), r, PI, 1.5 * PI, 48));
        let d = planar_path_deflection(&path, self.e * self.section.i(), v2(0.0, -p));
        let mut warnings = Vec::new();
        let rc_over_c = r / self.section.centroid_from_inner();
        if rc_over_c < 1.5 {
            warnings.push("bowl radius is under 1.5× the half-depth: very sharp curve, stresses are rough".into());
        }
        if d.y.abs() > 0.1 * (self.shank + r) {
            warnings.push(format!("large deflection ({} mm): linear theory is off; stiffen the hook", g(d.y.abs())));
        }
        Ok(HookResult {
            inner_stress: cs.inner,
            outer_stress: cs.outer,
            straight_inner: cs.straight_inner,
            sag: -d.y,
            sway: -d.x,
            assumptions: vec![
                "Winkler-Bach curved-beam stress at the bowl side (load line through the bowl centre)".into(),
                "deflection from bending only (unit-load method), linear elastic".into(),
            ],
            warnings,
            label: format!(
                "hook ({}, bowl radius {} mm, shank {} mm, {} N)",
                self.section.describe(),
                g(r),
                g(self.shank),
                g(p)
            ),
        })
    }
}

impl HookResult {
    pub fn facts(&self) -> Vec<String> {
        let mut v = vec![format!(
            "{}: peak stress {} MPa tension inside the bowl side ({}× the straight-beam figure), {} MPa compression outside; the load point sags {} mm and swings {} mm back towards the shank",
            self.label,
            g(self.inner_stress),
            g(self.inner_stress / self.straight_inner),
            g(self.outer_stress.abs()),
            g(self.sag),
            g(self.sway)
        )];
        v.extend(self.warnings.iter().map(|w| format!("warning: {w}")));
        v.push(format!("assumes {}", self.assumptions.join("; ")));
        v
    }
}

// ---------------------------------------------------------------------------------------------
// Classifier

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Beam,
    CurvedBeam,
    Plate,
    Shell,
    Solid,
}

/// What a solid looks like, in the few numbers the classifier needs.
#[derive(Clone, Debug, Default)]
pub struct ShapeDescriptor {
    /// Principal extents (any order), mm. See [`principal_extents`].
    pub extents: [f64; 3],
    /// Wall thickness if the part is hollow (a box, a tube, a bottle).
    pub wall: Option<f64>,
    /// Radius of curvature of the long axis, if it curves (hooks, clips).
    pub curvature_radius: Option<f64>,
    /// Section depth sampled along the long axis (for tapers).
    pub section_depths: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Classification {
    pub kind: ModelKind,
    /// Plain-language reason with the ratios, for the digest.
    pub reason: String,
    /// Sorted extents: length ≥ width ≥ thickness.
    pub length: f64,
    pub width: f64,
    pub thickness: f64,
    pub tapered: bool,
}

/// Pick the reduced model for a shape and say why.
pub fn classify(s: &ShapeDescriptor) -> Classification {
    let mut e = s.extents;
    e.sort_by(|a, b| b.total_cmp(a));
    let [l, w, t] = e;
    let tapered = match (
        s.section_depths.iter().cloned().reduce(f64::max),
        s.section_depths.iter().cloned().reduce(f64::min),
    ) {
        (Some(mx), Some(mn)) if mn > 0.0 => mx / mn > 1.3,
        _ => false,
    };
    let taper_note = if tapered { "; its section tapers, so the beam is tapered" } else { "" };
    let mk = |kind, reason: String| Classification { kind, reason, length: l, width: w, thickness: t, tapered };
    if t <= 0.0 {
        return mk(ModelKind::Solid, "a principal extent is zero: not a solid".into());
    }
    if let Some(wall) = s.wall
        && wall > 0.0
        && wall <= t / 10.0
    {
        return mk(
            ModelKind::Shell,
            format!("hollow with a {} mm wall, under a tenth of its smallest extent {} mm: thin shell", g(wall), g(t)),
        );
    }
    let (lw, lt, wt) = (l / w, l / t, w / t);
    // A curved bar (hook, clip, C-spring) fills a box much fatter than its section, so its
    // slenderness is judged against the section depth (sampled, else the smallest extent),
    // not against the box.
    if let Some(rc) = s.curvature_radius
        && rc > 0.0
        && rc <= 2.0 * l
    {
        let depth = s.section_depths.iter().cloned().filter(|d| *d > 0.0).reduce(f64::max).unwrap_or(t);
        if l / depth >= 4.0 {
            let note = if rc / depth < 5.0 {
                format!("radius {} mm is under 5× the section depth {} mm, so the inside fibre carries extra stress (curved-beam theory)", g(rc), g(depth))
            } else {
                format!("radius {} mm is over 5× the section depth {} mm, so curvature barely changes the stress", g(rc), g(depth))
            };
            return mk(ModelKind::CurvedBeam, format!("curved bar {}× longer than its {} mm section: {note}{taper_note}", g(l / depth), g(depth)));
        }
    }
    if lw >= 4.0 && lt >= 4.0 {
        return mk(ModelKind::Beam, format!("{} mm long, {}× its width and {}× its thickness: slender beam{taper_note}", g(l), g(lw), g(lt)));
    }
    if lt >= 8.0 && wt >= 8.0 {
        return mk(
            ModelKind::Plate,
            format!("{} × {} mm but only {} mm thick ({}× thinner than its width): plate", g(l), g(w), g(t), g(wt)),
        );
    }
    mk(
        ModelKind::Solid,
        format!(
            "{} × {} × {} mm: no direction is 4× longer than the others and it is not 8× thinner than wide, so it needs solid FEA",
            g(l),
            g(w),
            g(t)
        ),
    )
}

/// Principal axes and full extents of a point cloud (vertices of a mesh), longest first.
pub fn principal_extents(points: &[Vec3]) -> ([Vec3; 3], [f64; 3]) {
    if points.is_empty() {
        return ([Vec3::X, Vec3::Y, Vec3::Z], [0.0; 3]);
    }
    let n = points.len() as f64;
    let c = points.iter().fold(Vec3::ZERO, |a, &p| a + p) / n;
    let mut cov = [[0.0; 3]; 3];
    for p in points {
        let d = (*p - c).to_array();
        for i in 0..3 {
            for j in 0..3 {
                cov[i][j] += d[i] * d[j] / n;
            }
        }
    }
    let (vals, vecs) = jacobi3(cov);
    let mut order = [0usize, 1, 2];
    order.sort_by(|&a, &b| vals[b].total_cmp(&vals[a]));
    let axes = order.map(|k| Vec3 { x: vecs[0][k], y: vecs[1][k], z: vecs[2][k] });
    let ext = axes.map(|ax| {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in points {
            let s = p.dot(ax);
            lo = lo.min(s);
            hi = hi.max(s);
        }
        hi - lo
    });
    (axes, ext)
}

/// Eigenvalues and eigenvectors (columns) of a symmetric 3×3 matrix by cyclic Jacobi.
fn jacobi3(mut a: [[f64; 3]; 3]) -> ([f64; 3], [[f64; 3]; 3]) {
    let mut v = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..50 {
        let off = a[0][1].abs() + a[0][2].abs() + a[1][2].abs();
        if off < 1e-15 * (a[0][0].abs() + a[1][1].abs() + a[2][2].abs()).max(1e-300) {
            break;
        }
        for (p, q) in [(0, 1), (0, 2), (1, 2)] {
            if a[p][q].abs() < 1e-300 {
                continue;
            }
            let theta = (a[q][q] - a[p][p]) / (2.0 * a[p][q]);
            let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
            let t = if theta == 0.0 { 1.0 } else { t };
            let c = 1.0 / (t * t + 1.0).sqrt();
            let s = t * c;
            for k in 0..3 {
                let (akp, akq) = (a[k][p], a[k][q]);
                a[k][p] = c * akp - s * akq;
                a[k][q] = s * akp + c * akq;
            }
            for k in 0..3 {
                let (apk, aqk) = (a[p][k], a[q][k]);
                a[p][k] = c * apk - s * aqk;
                a[q][k] = s * apk + c * aqk;
            }
            for row in v.iter_mut() {
                let (vkp, vkq) = (row[p], row[q]);
                row[p] = c * vkp - s * vkq;
                row[q] = s * vkp + c * vkq;
            }
        }
    }
    ([a[0][0], a[1][1], a[2][2]], v)
}
