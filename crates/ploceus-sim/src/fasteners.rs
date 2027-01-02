//! Snap fits, living hinges, compliant flexures, and fasteners in printed plastic.
//!
//! Units: mm, N, MPa, N·mm, degrees for angles given by the caller.
//!
//! Sources:
//! - Cantilever snaps: Bayer/Covestro "Snap-Fit Joints for Plastics: A Design Guide"
//!   (constant section y = 0.67·ε·l²/h; thickness halving to the tip y = 1.09·ε·l²/h;
//!   deflection force P = (b·h²/6)·E·ε/l; mating force W = P·(μ + tan α)/(1 − μ·tan α)).
//!   Here the arm is solved as a tapered beam, which reproduces both factors and any taper.
//! - Living hinges: pure bending of a thin strip to radius R = L/θ, ε = t/(2R).
//! - Compliant mechanisms: pseudo-rigid-body model (Howell, "Compliant Mechanisms", 2001):
//!   cantilever with end force γ = 0.85, K_Θ = 2.65; fixed-guided segment as a parallelogram
//!   with two pivots of stiffness 2γK_Θ·EI/l. Checked against the exact elastica.
//! - Self-tapping screw pull-out: F = π·d_p·L·τ with τ = σ/√3 (Covestro/BASF/Ticona joining
//!   guides); strip torque from the power-screw relation (Shigley §8-2) plus head friction.
//! - Internal thread stripping: ISO 898 / Machinery's Handbook shear area
//!   A = π·d·L·(½ + 0.57735·(d − d₂)/P) with d₂ = d − 0.6495·P, i.e. 0.875·π·d·L.
//! - Heat-set inserts: knurl shear F = k·π·D·L·τ, k = 0.6 calibrated to published pull-out
//!   tests of M3 brass inserts in printed PLA (about 700–900 N; CNC Kitchen 2019–2021).
//! - Bolt bearing, shear-out and net tension: the three classic bolted-joint failure modes
//!   for composites (MIL-HDBK-17-3, Hart-Smith), with printed strengths by direction.

use ploceus_geom::math::Math;
use crate::budget::Budget;
use crate::fatigue::{fatigue_from_strain, FatigueResult, MeanStress};
use crate::material::{Class, Grain, Material, PrintFrame};
use crate::reduced::{g, Beam, Section, Support};
use ploceus_geom::Vec3;

// ---------------------------------------------------------------------------------------------
// Cantilever snap fits

/// A cantilever snap arm with a catch at its tip.
#[derive(Clone, Debug)]
pub struct SnapArm {
    /// Arm length from root to the catch, mm.
    pub length: f64,
    /// Thickness in the bending direction at the root, mm.
    pub root_thickness: f64,
    /// Thickness at the tip (same as root for a constant arm), mm.
    pub tip_thickness: f64,
    /// Width (across the bend), mm.
    pub width: f64,
    /// How far the catch must move to clear (the undercut), mm.
    pub undercut: f64,
    /// Lead-in angle of the catch, degrees (typically 25–35).
    pub insert_angle: f64,
    /// Retaining angle of the catch, degrees (90 = permanent).
    pub release_angle: f64,
    /// Friction coefficient; `None` uses the material's.
    pub friction: Option<f64>,
    /// True if it opens and closes over and over (uses the repeated-strain limit).
    pub repeated: bool,
}

#[derive(Clone, Debug)]
pub struct SnapResult {
    /// Strain at the arm root when the catch clears.
    pub strain: f64,
    /// Strain the printed material allows along the arm.
    pub allowed_strain: f64,
    pub root_stress: f64,
    /// Force to bend the arm by the undercut, N.
    pub deflection_force: f64,
    /// Push to snap it in, N.
    pub insert_force: f64,
    /// Pull to snap it out, N; `None` when it locks (only breaks out).
    pub release_force: Option<f64>,
    pub passes: bool,
    /// What to change, when it does not pass.
    pub fix: Option<String>,
    pub notes: Vec<String>,
}

fn mating_force(p: f64, mu: f64, angle_deg: f64) -> Option<f64> {
    let t = angle_deg.to_radians().dtan();
    let d = 1.0 - mu * t;
    if angle_deg >= 89.9 || d <= 1e-9 { None } else { Some(p * (mu + t) / d) }
}

/// Snap strain and forces. `arm_dir` is the direction along the arm (root to tip) in the
/// part's frame, so the print orientation sets the modulus and the allowed strain.
pub fn snap_fit(arm: &SnapArm, frame: &PrintFrame, arm_dir: Vec3) -> Result<SnapResult, String> {
    if !(arm.length > 0.0 && arm.root_thickness > 0.0 && arm.tip_thickness > 0.0 && arm.width > 0.0 && arm.undercut > 0.0) {
        return Err("snap arm needs positive length, thicknesses, width and undercut".into());
    }
    let m = frame.material;
    let e = frame.modulus_along(arm_dir);
    let root = Section::Rect { w: arm.width, h: arm.root_thickness };
    let tip = Section::Rect { w: arm.width, h: arm.tip_thickness };
    // Unit tip load, scaled to the undercut (linear).
    let unit = Beam::new(arm.length, root, e, Support::Cantilever).tapered_to(tip).point(arm.length, 1.0).solve()?;
    let p = arm.undercut / unit.max_deflection;
    let stress = unit.max_stress * p;
    let strain = stress / e;
    let allowed = if arm.repeated { frame.strain_repeated_along(arm_dir) } else { frame.strain_single_along(arm_dir) };
    let mu = arm.friction.unwrap_or(m.friction);
    let insert = mating_force(p, mu, arm.insert_angle).unwrap_or(f64::INFINITY);
    let release = mating_force(p, mu, arm.release_angle);
    let passes = strain <= allowed && insert.is_finite();
    let mut notes = Vec::new();
    let across = frame.material.grain == crate::material::Grain::Layers && arm_dir.try_normalized().map(|d| d.dot(frame.up).abs()).unwrap_or(0.0) > 0.7;
    if across {
        notes.push(format!(
            "the arm runs across the layers (print up), so it bends the layer bond and allows only {}% strain: lay it flat so it runs along the layers",
            g(allowed * 100.0)
        ));
    }
    if !insert.is_finite() {
        notes.push(format!("lead-in angle {}° is too steep for friction {}: it jams; use 25–35°", g(arm.insert_angle), g(mu)));
    }
    let fix = (strain > allowed).then(|| {
        let r = strain / allowed;
        // Strain goes as thickness / length² at a fixed undercut, so scaling the whole arm
        // section (root and tip together, keeping the taper) by 1/r brings it to the limit.
        let thickness = if (arm.tip_thickness - arm.root_thickness).abs() > 1e-9 * arm.root_thickness {
            format!(
                "{} mm thick at the root and {} mm at the tip (from {} and {})",
                g(arm.root_thickness / r * 0.98),
                g(arm.tip_thickness / r * 0.98),
                g(arm.root_thickness),
                g(arm.tip_thickness)
            )
        } else {
            format!("{} mm thick (from {})", g(arm.root_thickness / r * 0.98), g(arm.root_thickness))
        };
        format!(
            "root strain {}% is over the {}% {} allows {}: make the arm {} mm long (from {}), or {thickness}, or cut the undercut to {} mm (from {})",
            g(strain * 100.0),
            g(allowed * 100.0),
            m.name,
            if arm.repeated { "repeatedly" } else { "once" },
            g(arm.length * r.sqrt() * 1.02),
            g(arm.length),
            g(arm.undercut / r * 0.98),
            g(arm.undercut)
        )
    });
    Ok(SnapResult {
        strain,
        allowed_strain: allowed,
        root_stress: stress,
        deflection_force: p,
        insert_force: insert,
        release_force: release,
        passes,
        fix,
        notes,
    })
}

impl SnapResult {
    pub fn facts(&self) -> Vec<String> {
        let mut v = vec![format!(
            "snap: root strain {}% (allowed {}%), {} N to deflect, {} N to push in, {}",
            g(self.strain * 100.0),
            g(self.allowed_strain * 100.0),
            g(self.deflection_force),
            if self.insert_force.is_finite() { g(self.insert_force) } else { "jams".into() },
            match self.release_force {
                Some(r) => format!("{} N to pull out", g(r)),
                None => "locks (pulls out only by breaking)".into(),
            }
        )];
        if let Some(f) = &self.fix {
            v.push(format!("fix: {f}"));
        }
        v.extend(self.notes.iter().cloned());
        v
    }
}

// ---------------------------------------------------------------------------------------------
// Living hinges

#[derive(Clone, Debug)]
pub struct HingeResult {
    /// Surface strain when folded.
    pub strain: f64,
    pub allowed_strain: f64,
    /// Moment to hold it folded (N·mm), elastic estimate.
    pub moment: f64,
    /// Fatigue estimate for folding 0 → angle and back, when cycles were asked.
    pub fatigue: Option<FatigueResult>,
    pub passes: bool,
    pub fix: Option<String>,
}

/// A living hinge: a thin strip `thickness` × `length` (the bending length) × `width`, folded
/// by `angle_deg`. `along` is the direction across the fold line (along the strip's length);
/// printed hinges only survive when that runs along the layers.
pub fn living_hinge(frame: &PrintFrame, along: Vec3, thickness: f64, length: f64, width: f64, angle_deg: f64, cycles: Option<f64>) -> Result<HingeResult, String> {
    if !(thickness > 0.0 && length > 0.0 && width > 0.0) {
        return Err("hinge needs positive thickness, length and width".into());
    }
    let theta = angle_deg.abs().to_radians();
    let strain = thickness * theta / (2.0 * length);
    let allowed = frame.strain_repeated_along(along);
    let e = frame.modulus_along(along);
    let moment = e * width * thickness.powi(3) / 12.0 * theta / length;
    let fatigue = cycles.map(|_| fatigue_from_strain(frame, along, 0.0, strain, MeanStress::Goodman));
    let life_ok = match (&fatigue, cycles) {
        (Some(f), Some(n)) => f.cycles >= n,
        _ => true,
    };
    let passes = strain <= allowed && life_ok;
    let fix = (!passes).then(|| {
        // The strain the hinge may take: the repeated-strain limit, and when a life was asked,
        // also the largest strain that still lasts that many folds (bisection on the S-N life).
        let mut target = allowed;
        let mut why = format!("allowed {}%", g(allowed * 100.0));
        if let Some(n) = cycles
            && !life_ok
        {
            let lasts = |e: f64| fatigue_from_strain(frame, along, 0.0, e, MeanStress::Goodman).cycles >= n;
            let (mut lo, mut hi) = (0.0, strain.min(allowed));
            for _ in 0..60 {
                let mid = 0.5 * (lo + hi);
                if lasts(mid) { lo = mid } else { hi = mid }
            }
            if lo < target {
                target = lo;
                why = format!("{}% lasts {} folds", g(lo * 100.0), crate::fatigue::cycles_fmt(n));
            }
        }
        // ε = tθ/(2L): length and thickness for the target strain, with a 3 % margin so the
        // rounded numbers still pass.
        let need_l = thickness * theta / (2.0 * target) * 1.03;
        let need_t = 2.0 * target * length / theta * 0.97;
        format!(
            "hinge strain {}% ({why}): lengthen the bending strip to {} mm (from {}) or thin it to {} mm (from {})",
            g(strain * 100.0),
            g(need_l.max(length * 1.05)),
            g(length),
            g(need_t.min(thickness * 0.95)),
            g(thickness)
        )
    });
    Ok(HingeResult { strain, allowed_strain: allowed, moment, fatigue, passes, fix })
}

impl HingeResult {
    /// Digest lines: strain against the limit, holding moment, life if asked, and the fix.
    pub fn facts(&self) -> Vec<String> {
        let mut v = vec![format!(
            "living hinge: strain {}% when folded (allowed {}% repeated), {} N·mm to hold it folded{}",
            g(self.strain * 100.0),
            g(self.allowed_strain * 100.0),
            g(self.moment),
            match &self.fatigue {
                Some(f) => format!(", lasts {}", f.cycles_text()),
                None => String::new(),
            }
        )];
        if let Some(f) = &self.fix {
            v.push(format!("fix: {f}"));
        }
        v.push("assumes the strip bends to a uniform arc (ε = tθ/2L), linear elastic, folding 0 → angle and back".into());
        v
    }
}

// ---------------------------------------------------------------------------------------------
// Compliant mechanisms: pseudo-rigid-body model and the exact elastica

pub const PRBM_GAMMA: f64 = 0.85;
pub const PRBM_K_THETA: f64 = 2.65;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flex {
    /// Pseudo-rigid-body angle (rad).
    pub theta: f64,
    /// Tip position relative to the root, along the undeflected beam (x) and across (y).
    pub tip_x: f64,
    pub tip_y: f64,
}

/// Cantilever flexure with a force `f` (N) at the tip, perpendicular to the undeflected beam,
/// keeping its direction. Pseudo-rigid-body model.
pub fn prbm_cantilever(l: f64, ei: f64, f: f64) -> Flex {
    let k = PRBM_GAMMA * PRBM_K_THETA * ei / l;
    // K Θ = F γ l cos Θ, solved by Newton from the small-angle guess.
    let mut th = (f * PRBM_GAMMA * l / k).clamp(-1.4, 1.4);
    for _ in 0..50 {
        let r = k * th - f * PRBM_GAMMA * l * th.dcos();
        let dr = k + f * PRBM_GAMMA * l * th.dsin();
        let step = r / dr;
        th -= step;
        if step.abs() < 1e-14 {
            break;
        }
    }
    Flex { theta: th, tip_x: l * (1.0 - PRBM_GAMMA * (1.0 - th.dcos())), tip_y: PRBM_GAMMA * l * th.dsin() }
}

/// Fixed-guided flexure (a parallel-guide leg): the far end stays parallel; lateral force `f`.
/// Returns the lateral deflection and the PRB angle.
pub fn prbm_fixed_guided(l: f64, ei: f64, f: f64) -> Flex {
    let k = 2.0 * PRBM_GAMMA * PRBM_K_THETA * ei / l;
    let mut th = (f * PRBM_GAMMA * l / (2.0 * k)).clamp(-1.4, 1.4);
    for _ in 0..50 {
        let r = 2.0 * k * th - f * PRBM_GAMMA * l * th.dcos();
        let dr = 2.0 * k + f * PRBM_GAMMA * l * th.dsin();
        let step = r / dr;
        th -= step;
        if step.abs() < 1e-14 {
            break;
        }
    }
    Flex { theta: th, tip_x: l * (1.0 - PRBM_GAMMA * (1.0 - th.dcos())), tip_y: PRBM_GAMMA * l * th.dsin() }
}

/// Force needed for a cantilever flexure tip to move `y` mm sideways (PRBM, inverted).
pub fn prbm_force_for(l: f64, ei: f64, y: f64) -> Option<f64> {
    let s = y / (PRBM_GAMMA * l);
    if s.abs() >= 1.0 {
        return None;
    }
    let th = s.dasin();
    let k = PRBM_GAMMA * PRBM_K_THETA * ei / l;
    Some(k * th / (PRBM_GAMMA * l * th.dcos()))
}

/// Exact large-deflection cantilever (elastica) under a tip force `f` perpendicular to the
/// undeflected beam, by shooting on the root curvature with RK4. Stops and errs when the
/// budget runs out.
pub fn elastica_cantilever(l: f64, ei: f64, f: f64, budget: &mut Budget) -> Result<Flex, String> {
    let steps = 2000;
    let h = l / steps as f64;
    let q = f / ei;
    // State (θ, κ, x, y); θ' = κ, κ' = −q cos θ, x' = cos θ, y' = sin θ.
    let run = |k0: f64| -> (f64, f64, f64, f64) {
        let (mut th, mut k, mut x, mut y) = (0.0f64, k0, 0.0f64, 0.0f64);
        let d = |th: f64, k: f64| (k, -q * th.dcos(), th.dcos(), th.dsin());
        for _ in 0..steps {
            let a = d(th, k);
            let b = d(th + 0.5 * h * a.0, k + 0.5 * h * a.1);
            let c = d(th + 0.5 * h * b.0, k + 0.5 * h * b.1);
            let e = d(th + h * c.0, k + h * c.1);
            th += h / 6.0 * (a.0 + 2.0 * b.0 + 2.0 * c.0 + e.0);
            k += h / 6.0 * (a.1 + 2.0 * b.1 + 2.0 * c.1 + e.1);
            x += h / 6.0 * (a.2 + 2.0 * b.2 + 2.0 * c.2 + e.2);
            y += h / 6.0 * (a.3 + 2.0 * b.3 + 2.0 * c.3 + e.3);
        }
        (th, k, x, y)
    };
    // Tip moment is zero: κ(L) = 0. Root curvature lies in [0, qL] (or mirrored for f < 0).
    let (mut lo, mut hi) = if q >= 0.0 { (0.0, q * l) } else { (q * l, 0.0) };
    let mut res = run(0.5 * (lo + hi));
    for _ in 0..80 {
        if !budget.step() {
            budget.skip("elastica shooting stopped early: budget ran out");
            return Err(budget.check().unwrap_err().to_string());
        }
        let mid = 0.5 * (lo + hi);
        res = run(mid);
        // κ(L) grows with the root curvature.
        if res.1 > 0.0 { hi = mid } else { lo = mid }
        if hi - lo < 1e-13 * (q.abs() * l).max(1e-300) {
            break;
        }
    }
    Ok(Flex { theta: res.0, tip_x: res.2, tip_y: res.3 })
}

// ---------------------------------------------------------------------------------------------
// Screws, threads, inserts, bearing

#[derive(Clone, Debug)]
pub struct ScrewHold {
    /// Axial force that strips the threads out, N.
    pub pullout: f64,
    /// Torque that strips them while tightening, N·mm.
    pub strip_torque: f64,
    /// Suggested tightening torque, N·mm (half the stripping torque).
    pub tighten_torque: f64,
    /// Shear area used, mm².
    pub shear_area: f64,
    pub notes: Vec<String>,
}

impl ScrewHold {
    pub fn facts(&self, what: &str) -> Vec<String> {
        let mut v = vec![format!(
            "{what}: pulls out at about {} N; strips at {} N·m of torque, so tighten to {} N·m at most",
            g(self.pullout),
            g(self.strip_torque / 1000.0),
            g(self.tighten_torque / 1000.0)
        )];
        v.extend(self.notes.iter().cloned());
        v
    }
}

/// Torque to raise a load `f` on a 60° thread (power-screw relation, Shigley eq. 8-5 with the
/// thread half-angle) plus head friction at mean radius `r_head`.
pub fn thread_torque(f: f64, d_pitch: f64, pitch: f64, mu: f64, r_head: f64) -> f64 {
    let sec = 1.0 / 30f64.to_radians().dcos();
    let pi = std::f64::consts::PI;
    f * (d_pitch / 2.0 * (pitch + pi * mu * d_pitch * sec) / (pi * d_pitch - mu * pitch * sec) + mu * r_head)
}

/// What a screw is made of: where it starts to give and where it breaks, MPa.
#[derive(Clone, Debug, PartialEq)]
pub struct Grade {
    pub yields: f64,
    pub breaks: f64,
    /// How stiff, MPa.
    pub e: f64,
    /// `steel of class 8.8`.
    pub said: String,
    /// What its line says it is made of, where that is not known here: it is taken as steel, and no pass.
    pub unknown: Option<String>,
}

impl Grade {
    /// Steel of class 8.8: what a screw is taken to be when nothing says.
    pub fn usual() -> Grade {
        Grade { yields: 640.0, breaks: 800.0, e: 200_000.0, said: "steel of class 8.8".into(), unknown: None }
    }
    /// By a word for what it is made of or for its class (`brass`, `stainless`, `A4-80`, `10.9`), of a
    /// screw `d` thick: ISO 898-1 for steel, ISO 3506-1 for stainless (class 70 unless said),
    /// ISO 8839 for brass (CU2, and CU3 over 6 mm) and aluminium (AL1, the weakest sold). Plastic ones by
    /// what their makers give, nylon as it is once it has drawn water; titanium is grade 2 unless it says 5.
    pub fn named(word: &str, d: f64) -> Option<Grade> {
        let w = word.to_ascii_lowercase();
        let plain = match w.as_str() {
            "nylon" | "polyamide" | "plastic" | "pa" | "pa6" | "pa66" | "pa6.6" => Some((45.0, 60.0, 1_700.0, "nylon")),
            "peek" => Some((90.0, 95.0, 3_600.0, "PEEK")),
            "polycarbonate" | "pc" => Some((55.0, 60.0, 2_300.0, "polycarbonate")),
            "acetal" | "pom" | "delrin" => Some((55.0, 60.0, 2_700.0, "acetal")),
            "titanium" => Some((275.0, 345.0, 105_000.0, "titanium grade 2")),
            "ti-6al-4v" | "ti6al4v" => Some((828.0, 895.0, 114_000.0, "titanium grade 5")),
            _ => None,
        };
        if let Some((yields, breaks, e, said)) = plain {
            return Some(Grade { yields, breaks, e, said: said.into(), unknown: None });
        }
        let e = match w.as_str() { "brass" => 100_000.0, "aluminium" | "aluminum" => 70_000.0, _ => 200_000.0 };
        let of = |yields: f64, breaks: f64, said: String| Some(Grade { yields, breaks, e, said, unknown: None });
        match w.as_str() {
            "brass" => return if d <= 6.0 { of(340.0, 440.0, "brass".into()) } else { of(250.0, 370.0, "brass".into()) },
            "aluminium" | "aluminum" => return of(if d <= 10.0 { 230.0 } else { 180.0 }, 270.0, "aluminium".into()),
            "stainless" | "a2" | "a4" => return of(450.0, 700.0, format!("stainless steel {}-70", if w == "a4" { "A4" } else { "A2" })),
            _ => {}
        }
        if let Some((kind @ ("a2" | "a4"), class)) = w.split_once('-') {
            let (y, b) = match class { "50" => (210.0, 500.0), "70" => (450.0, 700.0), "80" => (600.0, 800.0), _ => return None };
            return of(y, b, format!("stainless steel {}-{class}", kind.to_uppercase()));
        }
        // (`10.9`: a tenth of a hundredth of what breaks it, and the share of that where it gives.)
        let known = ["4.6", "4.8", "5.6", "5.8", "6.8", "8.8", "9.8", "10.9", "12.9"];
        let (a, b) = known.contains(&w.as_str()).then(|| w.split_once('.'))??;
        let breaks = 100.0 * a.parse::<f64>().ok()?;
        of(breaks * b.parse::<f64>().ok()? / 10.0, breaks, format!("steel of class {w}"))
    }
    /// What such a screw takes itself, N: pulled, until it starts to give over the area its thread
    /// leaves, and pushed sideways through the thread (0.6 of that).
    pub fn takes(&self, d: f64, pitch: f64) -> (f64, f64) {
        let area = std::f64::consts::FRAC_PI_4 * (d - 0.9382 * pitch).max(0.5 * d).powi(2);
        (self.yields * area, 0.6 * self.yields * area)
    }
    /// The moment that folds it over the same area, N·mm: once it gives all through.
    pub fn folds(&self, d: f64, pitch: f64) -> f64 {
        self.yields * (d - 0.9382 * pitch).max(0.5 * d).powi(3) / 6.0
    }
    /// The torque that draws it as tight as it should be (70% of where it gives), N·mm, with the
    /// usual nut factor of 0.2.
    pub fn torque(&self, d: f64, pitch: f64) -> f64 {
        0.2 * d * 0.7 * self.takes(d, pitch).0
    }
}

/// Self-tapping (thread-forming) screw of major diameter `d` and `pitch` engaged `length` mm
/// in printed `mat`.
pub fn self_tapping(mat: &Material, d: f64, pitch: f64, length: f64) -> ScrewHold {
    let d_p = d - 0.6495 * pitch;
    let area = std::f64::consts::PI * d_p * length;
    let f = area * mat.shear_strength();
    let t = thread_torque(f, d_p, pitch, mat.friction, 0.8 * d);
    let mut notes = vec![format!(
        "assumes pull-out by shearing the {} on the pitch cylinder (⌀{} × {} mm) at {} shear strength {} MPa; walls at least the screw diameter",
        if mat.class == Class::Plastic { "plastic" } else { "material" },
        g(d_p),
        g(length),
        if mat.grain == Grain::Layers { "the across-layer" } else { "its" },
        g(mat.shear_strength())
    )];
    if length < 2.0 * d {
        notes.push(format!("engagement {} mm is under 2× the screw diameter: make the hole at least {} mm deep", g(length), g(2.0 * d)));
    }
    ScrewHold { pullout: f, strip_torque: t, tighten_torque: 0.5 * t, shear_area: area, notes }
}

/// What a thread of `d` holds of a sheet of wood for each mm² of its cylinder, MPa: out of the `edge` of the sheet or its face.
/// (What pulls its layers apart, 0.55 MPa of MDF, says nothing of that: an M5 12 deep held 54 N.) MDF: 1835 N in the face and 1430 in
/// the edge, the mean of boards of eight mills with a No. 10 screw (Wood Handbook FPL-GTR-190, table 12-6), taken as 25 mm deep.
/// Plywood: as solid wood, `108.25 G² D L` (eq. 8-10), less the 25% it gives for nails, and by a quarter less into end grain.
pub fn board_thread(mat: &Material, edge: bool) -> Option<f64> {
    if mat.grain != Grain::Sheet || mat.class != Class::Wood {
        return None;
    }
    if mat.name == "MDF" {
        return Some(if edge { 1430.0 } else { 1835.0 } / (std::f64::consts::PI * 4.83 * 25.4));
    }
    // (By its weight dry: 12% damp here.)
    let dry = mat.density / 1.1;
    Some(0.75 * if edge { 0.75 } else { 1.0 } * 108.25 * dry * dry / std::f64::consts::PI)
}

/// Machine screw in a printed (tapped or modelled) internal thread: thread-stripping area
/// 0.875·π·d·L.
pub fn internal_thread(mat: &Material, d: f64, pitch: f64, length: f64) -> ScrewHold {
    let d2 = d - 0.6495 * pitch;
    let area = std::f64::consts::PI * d * length * (0.5 + 0.57735 * (d - d2) / pitch);
    let f = area * mat.shear_strength();
    let t = thread_torque(f, d2, pitch, mat.friction, 0.8 * d);
    ScrewHold {
        pullout: f,
        strip_torque: t,
        tighten_torque: 0.5 * t,
        shear_area: area,
        notes: vec![format!("assumes the {} thread shears at its root (ISO 898 shear area){}", if mat.class == Class::Plastic { "plastic" } else { "cut" }, if mat.grain == Grain::Layers { ", across-layer shear strength" } else { "" })],
    }
}

/// Heat-set insert of outer (knurl) diameter `od` and length `length`, in a boss of outer
/// diameter `boss_od` (if known).
pub fn heat_set_insert(mat: &Material, od: f64, length: f64, boss_od: Option<f64>) -> ScrewHold {
    let k = 0.6;
    let area = std::f64::consts::PI * od * length;
    let f = k * area * mat.shear_strength();
    // Torque-out: knurl shear acting at the insert radius, with the same efficiency.
    let t = 0.67 * f * od / 2.0;
    let mut notes = vec!["pull-out from knurl shear (0.6 of the full cylinder, calibrated to M3 inserts in PLA, about 700–900 N); torque is the turn-out torque, tighten the screw to half".into()];
    if let Some(b) = boss_od {
        let wall = 0.5 * (b - od);
        let need = (0.4 * od).max(1.6);
        if wall < need {
            notes.push(format!(
                "boss wall {} mm around the insert is thin (want {} mm, four perimeters): make the boss ⌀{} mm",
                g(wall),
                g(need),
                g(od + 2.0 * need)
            ));
        }
    }
    if mat.hdt < 60.0 {
        notes.push(format!("{} softens at {} °C: inserts loosen in warm places", mat.name, g(mat.hdt)));
    }
    ScrewHold { pullout: f, strip_torque: t, tighten_torque: 0.5 * t, shear_area: area, notes }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JointMode {
    Bearing,
    ShearOut,
    NetTension,
}

#[derive(Clone, Debug)]
pub struct BearingResult {
    pub bearing: f64,
    pub shear_out: f64,
    pub net_tension: f64,
    /// Failure load of the weakest mode, N.
    pub capacity: f64,
    pub mode: JointMode,
    pub safety: f64,
    pub fix: Option<String>,
}

/// A pin or bolt of diameter `d` pulling on a printed plate `t` thick: hole centre `edge` mm
/// from the edge it pulls towards, plate `width` across the load. `load_dir` is the direction
/// of the pull, `hole_axis` the bolt axis, both in the part's frame.
#[allow(clippy::too_many_arguments)]
pub fn bolt_bearing(frame: &PrintFrame, load_dir: Vec3, hole_axis: Vec3, d: f64, t: f64, edge: f64, width: f64, load: f64) -> Result<BearingResult, String> {
    bolt_bearing_in(frame, None, load_dir, hole_axis, d, t, edge, width, load)
}

/// How much of a cut through a print is plastic, where it is `across` one pair of its faces with walls `walls.0` thick
/// under them, and `along` the other with `walls.1`: what lies in the walls counts in full, the infill between them by how
/// stiff it is.
pub fn solid_share(core: &crate::infill::Core, across: f64, along: f64, walls: (f64, f64)) -> f64 {
    let hollow = |len: f64, wall: f64| (1.0 - 2.0 * wall / len.max(1e-9)).max(0.0);
    1.0 - (1.0 - core.stiff) * hollow(across, walls.0) * hollow(along, walls.1)
}

/// The same for a print with infill behind its walls. (The wall round the hole carries the bolt as a loop does, by its two
/// sides.)
#[allow(clippy::too_many_arguments)]
pub fn bolt_bearing_in(frame: &PrintFrame, core: Option<&crate::infill::Core>, load_dir: Vec3, hole_axis: Vec3, d: f64, t: f64, edge: f64, width: f64, load: f64) -> Result<BearingResult, String> {
    if !(d > 0.0 && t > 0.0 && edge > d / 2.0 && width > d) {
        return Err(format!("hole ⌀{} needs the edge distance over the radius and the width over the diameter", g(d)));
    }
    let s_load = frame.strength_along(load_dir);
    let tau = if frame.material.class == Class::Wood {
        // (Along the grain wood shears at 7 to 14 MPa, more the denser it is: Wood Handbook, table
        // 5-3, a little under. What it takes pulled apart across the grain says nothing of that.)
        16.0 * frame.material.density
    } else {
        s_load.min(frame.strength_along(hole_axis)) / 3f64.sqrt()
    };
    let share = |along: f64, way: Vec3| core.map_or(1.0, |c| solid_share(c, t, along, (c.wall(hole_axis.to_array()), c.wall(way.to_array()))));
    let side = hole_axis.cross(load_dir);
    let [t_bearing, t_shear, t_net] = [t * share(d, side), t * share(edge - d / 2.0, load_dir), t * share(0.5 * (width - d), side)];
    let bearing = d * t_bearing * s_load;
    let shear_out = 2.0 * t_shear * (edge - d / 2.0) * tau;
    let net = (width - d) * t_net * s_load;
    let (capacity, mode) = [(bearing, JointMode::Bearing), (shear_out, JointMode::ShearOut), (net, JointMode::NetTension)]
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap();
    let safety = if load > 0.0 { capacity / load } else { f64::INFINITY };
    // Every mode under a factor of 2 gets its own fix, so following all of them passes.
    let mut fixes = Vec::new();
    if bearing < 2.0 * load {
        // A thicker plate helps every mode; a bigger bolt only when the edge distance and
        // width left around it still carry the load.
        let t_need = 2.0 * load / (d * s_load) * 1.01 * t / t_bearing;
        let d_need = 2.0 * load / (t_bearing * s_load) * 1.01;
        let bolt_ok = 2.0 * t_shear * (edge - d_need / 2.0) * tau >= 2.0 * load.max(0.0) && (width - d_need) * t_net * s_load >= 2.0 * load;
        fixes.push(if bolt_ok {
            format!("crushes under the bolt: use a ⌀{} mm bolt or make the plate {} mm thick", g(d_need), g(t_need))
        } else {
            format!("crushes under the bolt: make the plate {} mm thick (from {})", g(t_need), g(t))
        });
    }
    if shear_out < 2.0 * load {
        fixes.push(format!(
            "tears out to the edge: move the hole to {} mm from the edge (now {})",
            g(d / 2.0 + 2.0 * load / (2.0 * t_shear * tau)),
            g(edge)
        ));
    }
    if net < 2.0 * load {
        fixes.push(format!("breaks across the hole: widen to {} mm (now {})", g(d + 2.0 * load / (t_net * s_load)), g(width)));
    }
    let fix = (!fixes.is_empty()).then(|| fixes.join("; "));
    Ok(BearingResult { bearing, shear_out, net_tension: net, capacity, mode, safety, fix })
}

impl BearingResult {
    /// Digest lines: the weakest mode and its load, the safety factor, then the fix.
    pub fn facts(&self) -> Vec<String> {
        let mode = match self.mode {
            JointMode::Bearing => "crushing under the bolt (bearing)",
            JointMode::ShearOut => "tearing out to the edge (shear-out)",
            JointMode::NetTension => "breaking across the hole (net tension)",
        };
        let mut v = vec![format!(
            "bolted joint: fails first by {mode} at about {} N (bearing {} N, shear-out {} N, net tension {} N), safety factor {}",
            g(self.capacity),
            g(self.bearing),
            g(self.shear_out),
            g(self.net_tension),
            g(self.safety)
        )];
        if let Some(f) = &self.fix {
            v.push(format!("fix: {f}"));
        }
        v.push("assumes printed strength by direction, bolt snug (no clamp friction), safety factor 2 wanted".into());
        v
    }
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::*;
    use crate::material::lookup;
    use ploceus_geom::v3;

    fn close(a: f64, b: f64, rel: f64) {
        assert!((a - b).abs() <= rel * b.abs(), "{a} vs {b}");
    }

    /// A bolt through 5 mm of a print with 0.8 mm skins and walls: the infill between counts by its stiffness.
    #[test]
    fn a_bolt_in_a_hollow_print_bears_on_its_walls() {
        let m = lookup("PLA").unwrap().printed(Vec3::Z);
        let core = crate::infill::Core { stiff: 0.06, fill: 0.15, up: [0.0, 0.0, 1.0], sides: 0.9, flats: 0.8 };
        let of = |c| bolt_bearing_in(&m, c, Vec3::X, Vec3::Z, 6.0, 5.0, 12.0, 30.0, 100.0).unwrap();
        let (solid, hollow) = (of(None), of(Some(&core)));
        // 6 across with 0.9 on either side, 5 deep with 0.8 above and below: 1 - 0.94 (4.2/6)(3.4/5) = 0.553.
        close(hollow.bearing / solid.bearing, 0.5526, 1e-3);
        // 9 to the edge: 1 - 0.94 (7.2/9)(3.4/5) = 0.489; 12 either side: 1 - 0.94 (10.2/12)(3.4/5) = 0.457.
        close(hollow.shear_out / solid.shear_out, 0.4886, 1e-3);
        close(hollow.net_tension / solid.net_tension, 0.4567, 1e-3);
        // A plate no thicker than its skins is solid.
        close(solid_share(&core, 1.6, 100.0, (0.8, 0.9)), 1.0, 1e-12);
    }

    #[test]
    fn snap_matches_bayer_factors() {
        let petg = lookup("PETG").unwrap();
        let f = petg.printed(Vec3::Z);
        let mut arm = SnapArm {
            length: 15.0,
            root_thickness: 1.5,
            tip_thickness: 1.5,
            width: 6.0,
            undercut: 1.0,
            insert_angle: 30.0,
            release_angle: 90.0,
            friction: Some(0.3),
            repeated: false,
        };
        // Constant section: y = 0.67 ε l²/h  ⇒  ε = 1.5 y h / l² (exactly 3/2).
        let r = snap_fit(&arm, &f, Vec3::X).unwrap();
        close(r.strain, 1.5 * 1.0 * 1.5 / 225.0, 1e-9);
        // P = (b h²/6) E ε / l.
        close(r.deflection_force, 6.0 * 2.25 / 6.0 * petg.e_xy * r.strain / 15.0, 1e-9);
        // W = P (μ + tan α)/(1 − μ tan α).
        let t = 30f64.to_radians().dtan();
        close(r.insert_force, r.deflection_force * (0.3 + t) / (1.0 - 0.3 * t), 1e-12);
        assert!(r.release_force.is_none());
        // Thickness halving to the tip: y = 1.09 ε l²/h (Bayer; exact integral 1/0.9174).
        arm.tip_thickness = 0.75;
        let r2 = snap_fit(&arm, &f, Vec3::X).unwrap();
        close(1.0 / (r2.strain * 225.0 / 1.5), 1.09, 1e-2);
        assert!(r2.strain < r.strain, "taper lowers strain");
    }

    #[test]
    fn snap_fix_builds() {
        let pla = lookup("PLA").unwrap();
        let f = pla.printed(Vec3::Z);
        let arm = SnapArm {
            length: 8.0,
            root_thickness: 2.0,
            tip_thickness: 2.0,
            width: 5.0,
            undercut: 1.0,
            insert_angle: 30.0,
            release_angle: 45.0,
            friction: None,
            repeated: true,
        };
        let r = snap_fit(&arm, &f, Vec3::X).unwrap();
        assert!(!r.passes);
        let fix = r.fix.clone().unwrap();
        assert!(fix.contains("long"));
        assert!(r.release_force.is_some());
        // Following the length fix passes.
        let need = arm.length * (r.strain / r.allowed_strain).sqrt() * 1.02;
        let r2 = snap_fit(&SnapArm { length: need, ..arm.clone() }, &f, Vec3::X).unwrap();
        assert!(r2.passes, "{}", r2.strain);
        // Following the thickness fix passes too.
        let h = arm.root_thickness / (r.strain / r.allowed_strain) * 0.98;
        let r3 = snap_fit(&SnapArm { root_thickness: h, tip_thickness: h, ..arm.clone() }, &f, Vec3::X).unwrap();
        assert!(r3.passes);
        // Standing up (arm along print z) allows less and says why.
        let up = snap_fit(&arm, &f, Vec3::Z).unwrap();
        assert!(up.allowed_strain < r.allowed_strain);
        assert!(up.facts().iter().any(|l| l.contains("across the layers")));
        // Jamming lead-in.
        let jam = snap_fit(&SnapArm { insert_angle: 80.0, friction: Some(0.3), ..arm }, &f, Vec3::X).unwrap();
        assert!(!jam.passes && jam.facts()[0].contains("jams"));
    }

    #[test]
    fn living_hinge_strain() {
        let pa = lookup("PA12").unwrap();
        let f = pa.printed(Vec3::Z);
        // ε = t θ / (2 L): 0.4 mm folded 90° over 6 mm → 0.4·(π/2)/12.
        let r = living_hinge(&f, Vec3::X, 0.4, 6.0, 10.0, 90.0, Some(1000.0)).unwrap();
        close(r.strain, 0.4 * std::f64::consts::FRAC_PI_2 / 12.0, 1e-12);
        close(r.moment, pa.e_xy * 10.0 * 0.064 / 12.0 * std::f64::consts::FRAC_PI_2 / 6.0, 1e-12);
        assert!(r.fatigue.is_some());
        let bad = living_hinge(&f, Vec3::X, 1.2, 2.0, 10.0, 180.0, None).unwrap();
        assert!(!bad.passes && bad.fix.unwrap().contains("lengthen"));
    }

    #[test]
    fn prbm_against_elastica_and_small_deflection() {
        let (l, ei) = (40.0, 2000.0 * 10.0 * 1.0 / 12.0 * 8.0);
        let mut b = Budget::unlimited();
        // Small load: elastica → PL³/3EI.
        let p = 1e-4 * ei / (l * l);
        let ex = elastica_cantilever(l, ei, p, &mut b).unwrap();
        close(ex.tip_y, p * l.powi(3) / (3.0 * ei), 1e-6);
        // Large deflection: PRBM within 1.5% of l of the exact tip position for F l²/EI up to 2.5.
        for alpha2 in [0.5, 1.0, 2.0, 2.5] {
            let f = alpha2 * ei / (l * l);
            let ex = elastica_cantilever(l, ei, f, &mut b).unwrap();
            let pr = prbm_cantilever(l, ei, f);
            assert!((ex.tip_y - pr.tip_y).abs() < 0.015 * l, "{alpha2}: {} vs {}", ex.tip_y, pr.tip_y);
            assert!((ex.tip_x - pr.tip_x).abs() < 0.015 * l, "{alpha2}: {} vs {}", ex.tip_x, pr.tip_x);
        }
        // Bisshopp & Drucker (1945): F l²/EI = 1 gives vertical tip deflection 0.3017 l.
        let ex = elastica_cantilever(l, ei, ei / (l * l), &mut b).unwrap();
        close(ex.tip_y / l, 0.3017, 2e-3);
        // Inverse.
        let pr = prbm_cantilever(l, ei, 3.0);
        close(prbm_force_for(l, ei, pr.tip_y).unwrap(), 3.0, 1e-9);
        // Fixed-guided, small: F l³/(12 EI) within PRBM's 4%.
        let fg = prbm_fixed_guided(l, ei, p);
        close(fg.tip_y, p * l.powi(3) / (12.0 * ei), 0.04);
        // Budget runs out → error and a skip note.
        let mut tiny = Budget::unlimited().with_steps(3);
        assert!(elastica_cantilever(l, ei, 1.0, &mut tiny).is_err());
        assert_eq!(tiny.skipped().len(), 1);
    }

    #[test]
    fn screws_by_hand() {
        let pla = lookup("PLA").unwrap();
        // M3 self-tapper, pitch 1.06 (ST2.9-ish), 8 mm: F = π d_p L τ.
        let s = self_tapping(pla, 3.0, 1.06, 8.0);
        let dp = 3.0 - 0.6495 * 1.06;
        close(s.pullout, std::f64::consts::PI * dp * 8.0 * 30.0 / 3f64.sqrt(), 1e-12);
        assert!(s.strip_torque > 0.0 && s.tighten_torque < s.strip_torque);
        // Torque relation reduces to F·(P/2π) with no friction.
        close(thread_torque(100.0, 2.5, 0.5, 0.0, 3.0), 100.0 * 0.5 / (2.0 * std::f64::consts::PI), 1e-12);
        // Internal thread: 0.875 π d L.
        let t = internal_thread(pla, 3.0, 0.5, 6.0);
        close(t.shear_area, 0.875 * std::f64::consts::PI * 3.0 * 6.0, 1e-3);
        // Heat-set M3 insert (⌀4.6 × 5.7) in PLA lands in the published 700–900 N band.
        let h = heat_set_insert(pla, 4.6, 5.7, Some(6.0));
        assert!((700.0..900.0).contains(&h.pullout), "{}", h.pullout);
        assert!(h.notes.iter().any(|n| n.contains("boss wall")));
        assert!(s.facts("M3 screw")[0].contains("pulls out"));
    }

    #[test]
    fn bearing_modes() {
        let petg = lookup("PETG").unwrap();
        let f = petg.printed(Vec3::Z);
        // Hole along z, pulled along x: bearing d t X, shear-out 2 t (e − d/2) X/√3, net (w − d) t X.
        let r = bolt_bearing(&f, Vec3::X, Vec3::Z, 4.0, 3.0, 4.0, 20.0, 200.0).unwrap();
        let x = petg.tensile_xy;
        let tau = petg.tensile_z / 3f64.sqrt();
        close(r.bearing, 4.0 * 3.0 * x, 1e-12);
        close(r.shear_out, 2.0 * 3.0 * 2.0 * tau, 1e-12);
        close(r.net_tension, 16.0 * 3.0 * x, 1e-12);
        assert_eq!(r.mode, JointMode::ShearOut);
        // Following the fix (edge distance) restores a factor of 2.
        let load = 400.0;
        let r = bolt_bearing(&f, Vec3::X, Vec3::Z, 4.0, 3.0, 4.0, 20.0, load).unwrap();
        assert!(r.safety < 2.0 && r.fix.as_ref().unwrap().contains("from the edge"));
        // Shear-out fixed alone leaves bearing short, and the fix says both.
        assert!(r.fix.as_ref().unwrap().contains("crushes"));
        let t_need = 2.0 * load / (4.0 * x);
        let e_need = 2.0 + 2.0 * load / (2.0 * 3.0 * tau);
        let r2 = bolt_bearing(&f, Vec3::X, Vec3::Z, 4.0, t_need, e_need, 20.0, load).unwrap();
        assert!(r2.safety >= 2.0 - 1e-9 && r2.fix.is_none(), "{:?}", r2);
        assert!(bolt_bearing(&f, v3(1.0, 0.0, 0.0), Vec3::Z, 4.0, 3.0, 1.0, 20.0, 1.0).is_err());
    }
}
