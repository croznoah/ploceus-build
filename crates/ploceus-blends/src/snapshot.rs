//! Failures kept as fixtures ([`ploceus_solids::snapshot`]), and run again.

pub use ploceus_solids::snapshot::*;
use crate::capture::Call;
use crate::topo::Body;
use crate::KernelError;
use std::path::{Path, PathBuf};

/// A fixture read back.
pub struct Fixture {
    pub dir: PathBuf,
    pub call: Call,
    pub operands: Vec<Body>,
    /// The signature it failed with when written (`failure.json`).
    pub signature: Option<String>,
    /// What a regression test expects (`expect.txt`): `valid`, or `refuses <signature>`.
    pub expect: Option<String>,
}

/// Reads the fixture in `dir`.
pub fn load(dir: &Path) -> Result<Fixture, String> {
    let read = |n: &str| std::fs::read_to_string(dir.join(n)).map_err(|e| format!("{}: {e}", dir.join(n).display()));
    let call = Call::from_line(read("call.txt")?.lines().next().unwrap_or(""))?;
    let operands = call.operand_names().iter().map(|n| read(&format!("{n}.brep")).and_then(|t| crate::dump::load(&t).map_err(|e| format!("{n}.brep: {e}")))).collect::<Result<Vec<_>, _>>()?;
    let signature = read("failure.json").ok().and_then(|j| crate::Fault::signature_in_json(&j));
    let expect = read("expect.txt").ok().map(|s| s.trim().to_string());
    Ok(Fixture { dir: dir.to_path_buf(), call, operands, signature, expect })
}

impl Fixture {
    /// Runs the call again on the operands.
    pub fn replay(&self) -> Replay {
        let b = |k: usize| &self.operands[k];
        let r = match &self.call {
            Call::Boolean { op } => crate::boolean(b(0), b(1), *op),
            Call::FeatureBoolean { op } => crate::feature_boolean(b(0), b(1), *op),
            Call::Blend { edges, kind, size, feature } => crate::blend_sized(b(0), edges, *kind, *size, feature),
            Call::Shell { thickness, open, thick, feature } => crate::shell_varied(b(0), *thickness, open, thick, feature),
            Call::RestOfOutline { picked, kind, size, feature } => match crate::rest_of_outline(b(0), picked, b(1), *kind, *size, feature) {
                Some(e) => Err(e),
                None => Ok(b(1).clone()),
            },
        };
        match r {
            Ok(body) => {
                let ok = crate::check(&body).is_valid();
                Replay::Built(body, ok)
            }
            Err(e) => Replay::Failed(e),
        }
    }

    /// Whether replay outcome `r` is what `expect.txt` asks for (true without one).
    pub fn meets(&self, r: &Replay) -> Result<(), String> {
        let Some(want) = &self.expect else { return Ok(()) };
        match (want.as_str(), r) {
            ("valid", Replay::Built(_, true)) => Ok(()),
            ("valid", Replay::Built(_, false)) => Err("built an invalid body".into()),
            ("valid", Replay::Failed(e)) => Err(format!("refuses: {e} [{}]", e.fault.signature())),
            (w, Replay::Failed(e)) if w.strip_prefix("refuses ").is_some_and(|s| s == e.fault.signature()) => Ok(()),
            (w, Replay::Failed(e)) => Err(format!("expected {w}, refuses with another failure: {e} [{}]", e.fault.signature())),
            (w, Replay::Built(_, ok)) => Err(format!("expected {w}, but it now builds ({}): move it to `valid`", if *ok { "valid" } else { "invalid" })),
        }
    }

    /// The trace of a failure: its record, then each entity with its own tolerances (a face's
    /// edges and vertices, an edge and its vertices) against the kernel's resolution.
    pub fn trace(&self, e: &KernelError) -> String {
        let mut out = format!("error: {e}\nsignature: {}\nrecord: {}\n", e.fault.signature(), e.fault.summary());
        out.push_str(&format!("kernel resolution (tol::LINEAR): {:e} mm\n", ploceus_geom::tol::LINEAR));
        for ent in &e.fault.entities {
            let body = match (ent.body, self.operands.len()) {
                (Some(k), n) if (k as usize) < n => &self.operands[k as usize],
                (_, 0) => continue,
                _ => &self.operands[0],
            };
            out.push_str(&format!("  {} = {}\n", ent.role, ent.describe()));
            if let Some(f) = ent.face.filter(|f| f.ix() < body.faces.len()) {
                let face = &body.faces[f.ix()];
                for &l in &face.loops {
                    for &c in &body.loops[l.ix()].coedges {
                        let ei = body.coedges[c.ix()].edge;
                        out.push_str(&edge_line(body, ei));
                    }
                }
            }
            if let Some(ei) = ent.edge.filter(|e| e.ix() < body.edges.len()) {
                out.push_str(&edge_line(body, ei));
            }
        }
        out
    }
}

/// Copies the fixture in `src` to `<tests>/<name>/` with an `expect.txt` saying what it does
/// now: `valid` when it builds a valid body, else `refuses <signature>`. Returns that line.
pub fn promote(src: &Path, tests: &Path, name: &str) -> Result<String, String> {
    let fx = load(src)?;
    let dst = tests.join(name);
    std::fs::create_dir_all(&dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    for f in ["call.txt", "failure.json", "uv.svg", "curves.txt"].into_iter().map(String::from).chain(fx.call.operand_names().iter().map(|n| format!("{n}.brep"))) {
        let p = src.join(&f);
        if p.exists() {
            std::fs::copy(&p, dst.join(&f)).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    let expect = match fx.replay() {
        Replay::Built(_, true) => "valid".to_string(),
        Replay::Built(_, false) => return Err("the replay builds an invalid body: fix that before keeping it as a fixture".into()),
        Replay::Failed(e) => format!("refuses {}", e.fault.signature()),
    };
    std::fs::write(dst.join("expect.txt"), format!("{expect}\n")).map_err(|e| e.to_string())?;
    Ok(expect)
}
