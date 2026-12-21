//! Failure snapshots: a failed kernel operation written out as a fixture that replays on its
//! own, in milliseconds, without the language.
//!
//! With `PLOCEUS_DUMP_FAIL=<dir>` set, every outermost failure of a watched operation (a
//! boolean, a feature boolean, a blend, a shell, the rest-of-outline check: the operations
//! [`crate::capture`] keeps) is written to `<dir>/<pid>-<n>-<call>/`:
//!
//! - `<operand>.brep`: each operand body ([`crate::dump`] text: lossless, tolerances included);
//! - `call.txt`: the call in one line ([`Call::to_line`]: what [`load`] reads back);
//! - `failure.json`: the structured record ([`crate::Fault::to_json`]) with its signature;
//! - `repro.rs`: the call as Rust, a kernel test that loads the operands;
//! - `uv.svg` and `curves.txt` when the failing stage kept geometry (a boolean's face that
//!   could not be rebuilt: its boundary and section pieces in (u, v), and the marched curves).
//!
//! `cargo run --profile iter -p ploceus-kernel --example replay -- <fixture>` reruns just that
//! operation and prints the failure with the tolerances of the entities involved;
//! `--promote <name>` copies the fixture into `crates/ploceus-kernel/tests/fixtures/<name>/` with
//! an `expect.txt` (the signature it fails with, or `valid` once fixed), where
//! `tests/fixtures.rs` replays every fixture as a regression test.

use crate::capture::{Call, Failure};
use crate::topo::{Body, EdgeId, FaceId, Tag};
use crate::{BlendKind, BoolOp, KernelError, Size};
use ploceus_geom::Vec3;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

impl Call {
    /// The call in one line of tokens (strings quoted, numbers exact): what [`Call::from_line`] reads.
    pub fn to_line(&self) -> String {
        let ids = |v: &[EdgeId]| v.iter().map(|e| e.0.to_string()).collect::<Vec<_>>().join(" ");
        match self {
            Call::Boolean { op } => format!("boolean {op:?}"),
            Call::FeatureBoolean { op } => format!("feature_boolean {op:?}"),
            Call::Blend { edges, kind, size, feature } => format!("blend_sized {kind:?} {} {} edges {}", quote(feature), size_line(size), ids(edges)),
            Call::Shell { thickness, open, thick, feature } => {
                let open: Vec<String> = open.iter().map(|f| f.0.to_string()).collect();
                let thick: Vec<String> = thick.iter().map(|(t, w)| format!("{} {} {} {w:?}", quote(&t.feature), quote(&t.role), t.instance)).collect();
                format!("shell_varied {thickness:?} {} open {} ; thick {} ;", quote(feature), open.join(" "), thick.join(" "))
            }
            Call::RestOfOutline { picked, kind, size, feature } => format!("rest_of_outline {kind:?} {size:?} {} picked {}", quote(feature), ids(picked)),
        }
    }

    /// Reads [`Call::to_line`] back.
    pub fn from_line(line: &str) -> Result<Call, String> {
        let toks = tokens(line)?;
        let mut t = toks.iter().map(String::as_str);
        let mut next = |what: &str| t.next().ok_or_else(|| format!("call.txt: missing {what}"));
        let num = |s: &str| s.parse::<f64>().map_err(|_| format!("call.txt: bad number {s:?}"));
        let bool_op = |s: &str| match s {
            "Union" => Ok(BoolOp::Union),
            "Subtract" => Ok(BoolOp::Subtract),
            "Intersect" => Ok(BoolOp::Intersect),
            _ => Err(format!("call.txt: bad boolean {s:?}")),
        };
        let blend_kind = |s: &str| match s {
            "Fillet" => Ok(BlendKind::Fillet),
            "Chamfer" => Ok(BlendKind::Chamfer),
            _ => Err(format!("call.txt: bad blend kind {s:?}")),
        };
        let call = match next("call name")? {
            "boolean" => Call::Boolean { op: bool_op(next("op")?)? },
            "feature_boolean" => Call::FeatureBoolean { op: bool_op(next("op")?)? },
            "blend_sized" => {
                let kind = blend_kind(next("kind")?)?;
                let feature = next("feature")?.to_string();
                if next("size")? != "size" {
                    return Err("call.txt: expected `size`".into());
                }
                let (start, end) = (num(next("size start")?)?, num(next("size end")?)?);
                let mut w = next("edges")?;
                let mut along = None;
                if w == "along" {
                    let v: Vec<f64> = (0..5).map(|_| next("along").and_then(|s| num(s))).collect::<Result<_, _>>()?;
                    along = Some((Vec3 { x: v[0], y: v[1], z: v[2] }, v[3], v[4]));
                    w = next("edges")?;
                }
                if w != "edges" {
                    return Err("call.txt: expected `edges`".into());
                }
                let edges = t.map(|s| s.parse().map(EdgeId).map_err(|_| format!("call.txt: bad edge {s:?}"))).collect::<Result<_, _>>()?;
                Call::Blend { edges, kind, size: Size { start, end, along }, feature }
            }
            "shell_varied" => {
                let thickness = num(next("thickness")?)?;
                let feature = next("feature")?.to_string();
                if next("open")? != "open" {
                    return Err("call.txt: expected `open`".into());
                }
                let mut open = Vec::new();
                loop {
                    let s = next("open faces")?;
                    if s == ";" {
                        break;
                    }
                    open.push(FaceId(s.parse().map_err(|_| format!("call.txt: bad face {s:?}"))?));
                }
                if next("thick")? != "thick" {
                    return Err("call.txt: expected `thick`".into());
                }
                let mut thick = Vec::new();
                loop {
                    let s = next("thick")?;
                    if s == ";" {
                        break;
                    }
                    let role = next("role")?.to_string();
                    let instance = next("instance")?.parse().map_err(|_| "call.txt: bad instance".to_string())?;
                    let w = num(next("wall")?)?;
                    thick.push((Tag { feature: s.to_string(), role, instance }, w));
                }
                Call::Shell { thickness, open, thick, feature }
            }
            "rest_of_outline" => {
                let kind = blend_kind(next("kind")?)?;
                let size = num(next("size")?)?;
                let feature = next("feature")?.to_string();
                if next("picked")? != "picked" {
                    return Err("call.txt: expected `picked`".into());
                }
                let picked = t.map(|s| s.parse().map(EdgeId).map_err(|_| format!("call.txt: bad edge {s:?}"))).collect::<Result<_, _>>()?;
                Call::RestOfOutline { picked, kind, size, feature }
            }
            w => return Err(format!("call.txt: unknown call {w:?}")),
        };
        Ok(call)
    }
}

fn size_line(s: &Size) -> String {
    match s.along {
        None => format!("size {:?} {:?}", s.start, s.end),
        Some((d, a, b)) => format!("size {:?} {:?} along {:?} {:?} {:?} {a:?} {b:?}", s.start, s.end, d.x, d.y, d.z),
    }
}

pub(crate) fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn tokens(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cs = line.trim().chars().peekable();
    while let Some(&c) = cs.peek() {
        if c.is_whitespace() {
            cs.next();
        } else if c == '"' {
            cs.next();
            let mut s = String::new();
            loop {
                match cs.next() {
                    Some('\\') => s.push(cs.next().ok_or("call.txt: unfinished string")?),
                    Some('"') => break,
                    Some(c) => s.push(c),
                    None => return Err("call.txt: unfinished string".into()),
                }
            }
            out.push(s);
        } else {
            let mut s = String::new();
            while let Some(&c) = cs.peek() {
                if c.is_whitespace() {
                    break;
                }
                s.push(c);
                cs.next();
            }
            out.push(s);
        }
    }
    Ok(out)
}

/// Writes `fail` as a fixture in a new folder under `root` (`<pid>-<n>-<call>`). Errors are
/// reported on stderr, never raised: a snapshot must not change what the operation returns.
pub fn write_numbered(root: &Path, fail: &Failure) {
    static N: AtomicUsize = AtomicUsize::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let dir = root.join(format!("{}-{n:03}-{}-{}", std::process::id(), fail.call.name(), fail.error.fault.op.name()));
    if let Err(e) = write(&dir, fail) {
        eprintln!("PLOCEUS_DUMP_FAIL: could not write {}: {e}", dir.display());
    }
}

/// Writes `fail` as a fixture into `dir` (made if missing).
pub fn write(dir: &Path, fail: &Failure) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, b) in fail.call.operand_names().iter().zip(&fail.operands) {
        std::fs::write(dir.join(format!("{name}.brep")), crate::dump::save(b))?;
    }
    std::fs::write(dir.join("call.txt"), format!("{}\n", fail.call.to_line()))?;
    let e = &fail.error;
    std::fs::write(dir.join("failure.json"), e.fault.to_json(&e.message, e.hint.as_deref()))?;
    std::fs::write(dir.join("repro.rs"), repro_test(dir, fail))?;
    if let Some(d) = &e.fault.detail {
        std::fs::write(dir.join("uv.svg"), d.svg())?;
        let mut t = format!("# {}\n# marched curves (x y z per point, a blank line between curves)\n", d.face.as_deref().unwrap_or("face"));
        for c in &d.curves {
            for p in c {
                t.push_str(&format!("{:?} {:?} {:?}\n", p.x, p.y, p.z));
            }
            t.push('\n');
        }
        t.push_str("# uv pieces (u v per point)\n");
        for c in &d.uv {
            for p in c {
                t.push_str(&format!("{:?} {:?}\n", p.x, p.y));
            }
            t.push('\n');
        }
        std::fs::write(dir.join("curves.txt"), t)?;
    }
    Ok(())
}

/// The kernel test reproducing `fail` from the fixture in `dir`.
fn repro_test(dir: &Path, fail: &Failure) -> String {
    let name: String = dir.file_name().and_then(|s| s.to_str()).unwrap_or("fixture").chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let loads: Vec<String> = fail.call.operand_names().iter().map(|n| format!("    let {n} = load(\"{}\");\n", dir.join(format!("{n}.brep")).display())).collect();
    format!(
        "#[test]\nfn repro_{}() {{\n    use ploceus_kernel::*;\n    let load = |p: &str| dump::load(&std::fs::read_to_string(p).unwrap()).unwrap();\n{}    let r = {};\n    // fails with: {}\n    let b = r.unwrap_or_else(|e| panic!(\"{{}} [{{}}]\", e, e.fault.signature()));\n    assert!(check(&b).is_valid(), \"{{:?}}\", check(&b).problems);\n}}\n",
        name.trim_start_matches(|c: char| c.is_ascii_digit() || c == '_'),
        loads.join(""),
        fail.call.rust(),
        fail.error.fault.signature()
    )
}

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

/// What a replay came to.
pub enum Replay {
    /// It built, and the result is valid (`true`) or not.
    Built(Body, bool),
    Failed(KernelError),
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

fn edge_line(b: &Body, e: EdgeId) -> String {
    let ed = &b.edges[e.ix()];
    let (vs, ve) = (&b.vertices[ed.start.ix()], &b.vertices[ed.end.ix()]);
    let flag = if ed.tol > ploceus_geom::tol::LINEAR || vs.tol > ploceus_geom::tol::LINEAR || ve.tol > ploceus_geom::tol::LINEAR { "  <- wider than the resolution" } else { "" };
    format!(
        "    edge {} ({}, {:.4} mm): tol {:e}; vertex {} tol {:e}, vertex {} tol {:e}{flag}\n",
        e.0,
        crate::fault::curve_kind(&ed.curve),
        ed.curve.length(ed.t0.min(ed.t1), ed.t0.max(ed.t1)),
        ed.tol,
        ed.start.0,
        vs.tol,
        ed.end.0,
        ve.tol
    )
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
