//! `ploceus seqfuzz`: feature sequences of 3-20 language-level operations, generated as .weave
//! programs and built through ploceus-eval (in `ploceus classify` children), so real feature
//! semantics are exercised: bosses, blocks, holes, pockets, notches and side slots placed on a
//! base, patterns, a shell, fillets and chamfers on edge selections and their lists.
//!
//!     ploceus seqfuzz [--seed S] [--n N] [--out dir] [--jobs n] [--cap 30s] [--reduce N]
//!                   [--record] [--baseline] [--accept-rise] [--quiet]
//!
//! Each program carries one parameter edit, `param e`, placed where changing it splits, merges
//! or eliminates faces: a hole sliding out through a side, a block's top meeting its
//! neighbour's, a pocket's floor reaching the bottom, a block moving flush with a side. It is
//! built at the transition and 0.01 mm either side. Relations checked on every program:
//!
//! - `edit`: the three builds near one transition are equivalent inputs: one refusing while
//!   another builds is an investigation case (`asymmetric`); a failure in any is a failure.
//! - `order`: a fillet or chamfer on a list of selections (`[a.top.edges, b.top.edges]`) built
//!   with the list reversed gives the same parts (volume, area, counts) or the same refusal.
//! - `cache`: an edit built in the process that built the program first (rebuild cache warm)
//!   gives exactly what a cold build gives.
//!
//! Every build must come out valid or refused with a registered code and a fix line
//! (`classify`); anything else is a failure. Failures are reduced (`ploceus reduce`, at most
//! `--reduce` of them, default 5) to minimal designs written beside the program as
//! `<name>.reduced.weave`. Programs are written to `--out` (default `target/seqfuzz/<seed>`);
//! the run's counts can be recorded in `corpus/history.tsv` (runner `seqfuzz`).
//!
//! Exit status 1 when any build failed, a relation found two different valid results, or the
//! baseline check failed.

use super::history::Tally;
use super::outcome::{Outcome, PartNumbers, Status, parse_parts};
use super::{flag, pool};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

/// A small fixed generator (xorshift) per (seed, index).
struct Rng(u64);

impl Rng {
    fn new(seed: u64, index: u64) -> Rng {
        let mut z = seed ^ 0x5e9_f022 ^ index.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        Rng((z ^ (z >> 31)) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % (hi - lo + 1) as u64) as i64
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[(self.next() % xs.len() as u64) as usize]
    }
    fn coin(&mut self) -> bool {
        self.next() & 1 == 1
    }
}

/// The parameter edit of a program: its kind and the three values built.
#[derive(Clone, Debug)]
pub struct Edit {
    pub kind: &'static str,
    pub values: [f64; 3],
}

#[derive(Clone, Debug)]
pub struct Program {
    pub text: String,
    pub edit: Edit,
    /// The program with every blend's list of selections reversed (None: no list).
    pub reordered: Option<String>,
    /// Operations after the base.
    pub ops: usize,
    /// The kinds of operation in it, in order.
    pub kinds: Vec<&'static str>,
}

fn num(x: f64) -> String {
    let s = format!("{:.3}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// Program `index` of `seed`.
pub fn generate(seed: u64, index: u64) -> Program {
    let mut g = Rng::new(seed, index);
    let (w, d, h) = (g.int(6, 16) as f64 * 5.0, g.int(5, 12) as f64 * 5.0, g.int(2, 6) as f64 * 5.0);
    let n_ops = g.int(3, 20) as usize;
    let mut lines: Vec<String> = Vec::new();
    let mut kinds: Vec<&'static str> = Vec::new();
    let corner = g.pick(&[2.0, 4.0, 6.0]);
    let base = match g.int(0, 2) {
        0 => format!("base = box({}, {}, h: {})", num(w), num(d), num(h)),
        1 => format!("base = rounded_box(size({}, {}), h: {}, r: {})", num(w), num(d), num(h), num(corner)),
        _ => format!("base = cylinder(d: {}, h: {})", num(w.min(d)), num(h)),
    };
    let round = base.contains("cylinder");
    let square = base.starts_with("base = box");
    lines.push(base);
    // Features made so far that have a `top` face and outline (bosses, blocks), and cuts with an
    // `opening` (holes, pockets).
    // Each with the size its blends are measured against (its smallest dimension).
    let mut tops: Vec<(String, f64)> = vec![("base".into(), (h / 2.0).min(w.min(d) / 8.0).min(if square || round { 1e9 } else { corner }))];
    let mut openings: Vec<(String, f64)> = Vec::new();
    let mut shelled = false;
    // Where features go on the top: the base's top, then a pocket's floor (`inset` in from the
    // outline) once a pocket is cut; nothing more once a pocket may run through (`locked`).
    let mut face = "base.top".to_string();
    let mut inset = 0.0;
    let mut locked = false;
    // Selections blended already (a second blend of the same edges selects nothing).
    let mut blended: Vec<String> = Vec::new();
    // A point on the top, inside by `m`.
    let inside = |g: &mut Rng, m: f64| {
        let (hx, hy) = if round { let r = w.min(d) / 2.0 / 2f64.sqrt(); (r, r) } else { (w / 2.0, d / 2.0) };
        let x = (g.int(-8, 8) as f64 / 8.0) * (hx - m).max(0.0);
        let y = (g.int(-8, 8) as f64 / 8.0) * (hy - m).max(0.0);
        (x, y)
    };
    let edit_at = g.int(0, n_ops as i64 - 1) as usize;
    let edit_kind = g.int(0, 3);
    let mut edit = Edit { kind: "", values: [0.0; 3] };
    let mut param = String::new();
    for k in 0..n_ops {
        let name = format!("f{k}");
        if k == edit_at {
            // The transition feature, driven by `e`.
            match edit_kind {
                0 if !round && inset == 0.0 && !locked => {
                    // A hole sliding out through the +x side: tangent at e = w/2 - r.
                    let r = g.pick(&[1.5, 2.5, 4.0]);
                    let t = w / 2.0 - r;
                    edit = Edit { kind: "hole reaches a side", values: [t - 0.01, t, t + 0.01] };
                    param = format!("param e = {} in {}..{}", num(t - 1.0), num(t - 2.0), num(t + 2.0));
                    lines.push(format!("{name} = cut hole(d: {}) on base.top at {{x: e, y: {}}} through", num(2.0 * r), num(inside(&mut g, r + 1.0).1)));
                    openings.push((name.clone(), r));
                    kinds.push("edit-hole");
                }
                1 | 3 if locked || inset > 0.0 || edit_kind == 1 => {
                    // Two blocks side by side on the top: their tops meet at e = hb.
                    let (bw, bd, hb) = (g.pick(&[5.0, 8.0, 10.0]), g.pick(&[5.0, 8.0]), g.pick(&[3.0, 5.0, 8.0]));
                    let (x, y) = inside(&mut g, bw + 2.0 + inset);
                    // Once a pocket may run through, they stand on the bottom face instead.
                    let on = if locked { "base.bottom" } else { face.as_str() };
                    lines.push(format!("{name}a = add box({}, {}, h: {}) on {on} at {{x: {}, y: {}}}", num(bw), num(bd), num(hb), num(x - bw / 2.0), num(y)));
                    lines.push(format!("{name} = add box({}, {}, h: e) on {on} at {{x: {}, y: {}}}", num(bw), num(bd), num(x + bw / 2.0), num(y)));
                    edit = Edit { kind: "tops meet", values: [hb - 0.01, hb, hb + 0.01] };
                    param = format!("param e = {} in 0.5..{}", num(hb + 2.0), num(hb + 4.0));
                    tops.push((format!("{name}a"), bw.min(bd).min(hb) / 2.0));
                    tops.push((name.clone(), bw.min(bd).min(hb) / 2.0));
                    kinds.push("edit-blocks");
                }
                2 if !shelled && inset == 0.0 && !locked => {
                    // A pocket whose floor reaches the bottom at e = h.
                    let ins = g.pick(&[2.0, 3.0, 5.0]);
                    locked = true;
                    edit = Edit { kind: "pocket floor reaches the bottom", values: [h - 0.01, h, h + 0.01] };
                    param = format!("param e = {} in 0.5..{}", num(h / 2.0), num(h + 2.0));
                    lines.push(format!("{name} = cut pocket(inset: {}, depth: e, r: {}) on base.top", num(ins), num(g.pick(&[1.0, 2.0]))));
                    openings.push((name.clone(), ins.min(2.0)));
                    kinds.push("edit-pocket");
                }
                _ => {
                    // A block on the top moving flush with the +y side at e = d/2 - bd/2.
                    let (bw, bd, bh) = (g.pick(&[6.0, 10.0]), g.pick(&[4.0, 6.0]), g.pick(&[3.0, 6.0]));
                    let t = if round { w.min(d) / 2.0 - bd / 2.0 } else { d / 2.0 - bd / 2.0 };
                    edit = Edit { kind: "block flush with a side", values: [t - 0.01, t, t + 0.01] };
                    param = format!("param e = {} in {}..{}", num(t - 2.0), num(t - 4.0), num(t + 2.0));
                    lines.push(format!("{name} = add box({}, {}, h: {}) on base.top at {{x: 0, y: e}}", num(bw), num(bd), num(bh)));
                    tops.push((name.clone(), bw.min(bd).min(bh) / 2.0));
                    kinds.push("edit-flush");
                }
            }
            continue;
        }
        let mut op = g.int(0, 12);
        // A shell comes first, as in real parts (hollow the body, then add to it).
        if op == 9 && k > 1 {
            op = 10;
        }
        // Nothing stands on the top once a pocket may run through: blend instead.
        if locked && matches!(op, 0..=5 | 8 | 12) {
            op = 10 + (op & 1);
        }
        match op {
            0 | 1 => {
                let (dd, bh) = (g.pick(&[4.0, 6.0, 8.0, 12.0]), g.pick(&[3.0, 5.0, 8.0]));
                let (x, y) = inside(&mut g, dd / 2.0 + 1.0 + inset);
                lines.push(format!("{name} = add cylinder(d: {}, h: {}) on {face} at {{x: {}, y: {}}}", num(dd), num(bh), num(x), num(y)));
                tops.push((name, (dd / 2.0).min(bh)));
                kinds.push("boss");
            }
            2 => {
                let (bw, bd) = (g.pick(&[4.0f64, 8.0, 12.0]), g.pick(&[3.0f64, 6.0, 10.0]));
                let bh = g.pick(&[2.0, 4.0, 6.0]);
                let (x, y) = inside(&mut g, bw.max(bd) / 2.0 + inset);
                lines.push(format!("{name} = add box({}, {}, h: {}) on {face} at {{x: {}, y: {}}}", num(bw), num(bd), num(bh), num(x), num(y)));
                tops.push((name, bw.min(bd).min(bh) / 2.0));
                kinds.push("block");
            }
            3 | 4 => {
                let dd = g.pick(&[2.0, 3.0, 4.0, 6.5]);
                let (x, y) = inside(&mut g, dd / 2.0 + 0.5 + inset);
                let how = if g.coin() { "through".to_string() } else { format!("depth: {}", num(g.pick(&[2.0f64, 4.0]).min(h - 0.5))) };
                if how == "through" {
                    lines.push(format!("{name} = cut hole(d: {}) on {face} at {{x: {}, y: {}}} through", num(dd), num(x), num(y)));
                } else {
                    lines.push(format!("{name} = cut hole(d: {}, {how}) on {face} at {{x: {}, y: {}}}", num(dd), num(x), num(y)));
                }
                openings.push((name, dd / 2.0));
                kinds.push("hole");
            }
            5 if !shelled && inset == 0.0 => {
                let ins = g.pick(&[3.0, 5.0, 8.0]);
                lines.push(format!("{name} = cut pocket(inset: {}, depth: {}, r: {}) on base.top", num(ins), num((h * g.pick(&[0.3, 0.6])).max(1.0)), num(g.pick(&[1.0, 2.0, 3.0]))));
                openings.push((name.clone(), ins.min(2.0)));
                face = format!("{name}.floor");
                inset = ins;
                kinds.push("pocket");
            }
            6 if !round => {
                // A notch across the outline.
                let (nw, nd) = (g.pick(&[3.0, 5.0]), g.pick(&[4.0, 6.0]));
                let x = (g.int(-4, 4) as f64 / 4.0) * (w / 2.0 - nw);
                lines.push(format!("{name} = cut box({}, {}, h: {}) on base.top at {{x: {}, y: {}}}", num(nw), num(nd), num(g.pick(&[1.0, 2.0, h.min(4.0)])), num(x), num(d / 2.0)));
                openings.push((name, nw / 2.0));
                kinds.push("notch");
            }
            7 if !round => {
                let side = g.pick(&["-x", "+x", "-y", "+y"]);
                lines.push(format!("{name} = cut slot({}, {}) on base.side({side}) at {{z: {}}} through wall", num(g.pick(&[6.0, 10.0])), num(g.pick(&[2.0f64, 3.0]).min(h - 2.0).max(1.0)), num(h / 2.0)));
                kinds.push("side slot");
            }
            8 => {
                let pat = match g.int(0, 2) {
                    0 if !round => format!("corners({}, {})", num(w - 8.0), num(d - 8.0)),
                    1 => format!("row({}, {})", g.int(2, 4), num(g.pick(&[5.0, 8.0]))),
                    _ => format!("circle({}, d: {})", g.int(3, 6), num((w.min(d) * 0.5).max(8.0))),
                };
                lines.push(format!("{name} = cut hole(d: {}) on {face} at {pat} through", num(g.pick(&[2.0, 3.0]))));
                openings.push((name, 1.0));
                kinds.push("pattern");
            }
            9 if !shelled && k + 1 < n_ops => {
                lines.push(format!("{name} = shell base.bottom {}", num(g.pick(&[1.2f64, 1.6, 2.0]).min(h / 4.0))));
                shelled = true;
                kinds.push("shell");
            }
            10 | 11 => {
                let blend = if g.int(0, 2) == 0 { "chamfer" } else { "fillet" };
                let (t, dim) = tops[(g.next() % tops.len() as u64) as usize].clone();
                let (sel, dim) = match g.int(0, 5) {
                    0 => (format!("{t}.top.edges"), dim),
                    1 if t == "base" && square => ("base.edges(along: z)".to_string(), w.min(d) / 4.0),
                    2 if t != "base" => (format!("{t}.bottom.edges"), dim),
                    3 if !openings.is_empty() => {
                        let (o, od) = openings[(g.next() % openings.len() as u64) as usize].clone();
                        (format!("{o}.opening.edges"), od)
                    }
                    4 if tops.len() > 1 => {
                        let (u, ud) = tops[(g.next() % tops.len() as u64) as usize].clone();
                        if u == t { (format!("edges({t}.top, {t})"), dim) } else { (format!("[{t}.top.edges, {u}.top.edges]"), dim.min(ud)) }
                    }
                    _ => (format!("edges({t}.top, {t})"), dim),
                };
                if blended.contains(&sel) {
                    continue;
                }
                blended.push(sel.clone());
                // Sizes from small to close to what the feature has room for.
                let size = ((dim * g.pick(&[0.1, 0.2, 0.3, 0.45])).max(0.2) * 10.0).round() / 10.0;
                lines.push(format!("{name} = {blend} {sel} {}", num(size)));
                kinds.push(if blend == "fillet" { "fillet" } else { "chamfer" });
            }
            _ => {
                let (dd, bh) = (g.pick(&[3.0, 5.0]), g.pick(&[2.0, 4.0]));
                let (x, y) = inside(&mut g, dd + 1.0 + inset);
                lines.push(format!("{name} = add cylinder(d: {}, h: {}) on {face} at {{x: {}, y: {}}}", num(dd), num(bh), num(x), num(y)));
                tops.push((name, (dd / 2.0).min(bh)));
                kinds.push("boss");
            }
        }
    }
    // Often the part is rounded off at the end.
    if g.int(0, 3) == 0 {
        lines.push(format!("soft = fillet outside {}", num(g.pick(&[0.3, 0.6, 1.0]))));
        kinds.push("fillet outside");
    }
    if param.is_empty() {
        // The edit's feature could not be placed (a round base has no +x side for a hole):
        // the blocks whose tops meet fit any base.
        let (bw, bd, hb) = (5.0, 5.0, 4.0);
        lines.push(format!("ea = add box({}, {}, h: {}) on base.top at {{x: -2.5, y: 0}}", num(bw), num(bd), num(hb)));
        lines.push(format!("eb = add box({}, {}, h: e) on base.top at {{x: 2.5, y: 0}}", num(bw), num(bd)));
        edit = Edit { kind: "tops meet", values: [hb - 0.01, hb, hb + 0.01] };
        param = format!("param e = {} in 0.5..{}", num(hb + 2.0), num(hb + 4.0));
        kinds.push("edit-blocks");
    }
    let render = |lines: &[String]| {
        let mut t = format!("design seq_{seed:x}_{index} \"generated by ploceus seqfuzz\"\n\n{param}\n\npart p material PLA {{\n");
        for l in lines {
            let _ = writeln!(t, "  {l}");
        }
        t.push_str("}\n");
        t
    };
    let text = render(&lines);
    let lists: Vec<String> = lines
        .iter()
        .map(|l| match (l.find('['), l.find(']')) {
            (Some(a), Some(b)) if b > a => {
                let inner: Vec<&str> = l[a + 1..b].split(", ").collect();
                let rev: Vec<&str> = inner.into_iter().rev().collect();
                format!("{}[{}]{}", &l[..a], rev.join(", "), &l[b + 1..])
            }
            _ => l.clone(),
        })
        .collect();
    let reordered = (lists != lines).then(|| render(&lists));
    Program { text, edit, reordered, ops: n_ops, kinds }
}

/// One program's builds.
struct Ran {
    /// The program at its default, then at each edit value.
    builds: Vec<(Outcome, Option<Vec<PartNumbers>>)>,
    /// The reordered program (default values), if any.
    reordered: Option<(Outcome, Option<Vec<PartNumbers>>)>,
    /// The last edit value built after the program in the same process.
    warm: (Outcome, Option<Vec<PartNumbers>>),
}

/// A relation's finding on one program.
#[derive(Clone, Debug)]
struct Finding {
    relation: &'static str,
    class: &'static str,
    detail: String,
}

impl Finding {
    fn failure(&self) -> bool {
        self.class == "differs" || self.class == "failed"
    }
}

fn status_word(o: &Outcome) -> String {
    match o.status {
        Status::Refused => format!("refused {}", o.codes.join(",")),
        s => s.word().to_string(),
    }
}

/// Compares two builds of equivalent inputs. `exact`: bit-for-bit (cache), else within the
/// kernel's resolution (2 x area x 1e-4 mm, as the kernel fuzz's relations).
fn compare(relation: &'static str, a: &(Outcome, Option<Vec<PartNumbers>>), b: &(Outcome, Option<Vec<PartNumbers>>), exact: bool) -> Option<Finding> {
    let (oa, ob) = (&a.0, &b.0);
    let both = || format!("{} / {}", status_word(oa), status_word(ob));
    if oa.status.is_failure() || ob.status.is_failure() {
        return None; // counted as failures of the builds themselves
    }
    match (oa.status, ob.status) {
        (Status::Valid, Status::Valid) => {
            let (Some(pa), Some(pb)) = (&a.1, &b.1) else { return None };
            if pa.len() != pb.len() {
                return Some(Finding { relation, class: "differs", detail: format!("{} parts against {}", pa.len(), pb.len()) });
            }
            for (x, y) in pa.iter().zip(pb) {
                let dv = (x.1 - y.1).abs();
                let res = if exact { 1e-9 * (x.1.abs() + 1.0) } else { 2.0 * x.2.max(y.2) * 1e-4 + 1e-7 * x.1.abs() };
                if dv > res {
                    return Some(Finding { relation, class: "differs", detail: format!("part {}: volume {:.6} against {:.6}", x.0, x.1, y.1) });
                }
                if (x.3, x.4, x.5) != (y.3, y.4, y.5) {
                    return Some(Finding { relation, class: "topology", detail: format!("part {}: {}f/{}e/{}v against {}f/{}e/{}v", x.0, x.3, x.4, x.5, y.3, y.4, y.5) });
                }
            }
            None
        }
        (Status::Refused, Status::Refused) if oa.codes == ob.codes || !exact => None,
        (Status::Timeout, _) | (_, Status::Timeout) => None,
        (Status::Valid, _) | (_, Status::Valid) => Some(Finding { relation, class: "asymmetric", detail: both() }),
        _ => Some(Finding { relation, class: "differs", detail: both() }),
    }
}

fn findings(p: &Program, r: &Ran) -> Vec<Finding> {
    let mut out = Vec::new();
    // Edit: the three builds near the transition.
    for i in 1..r.builds.len() {
        for j in i + 1..r.builds.len() {
            if let Some(mut f) = compare("edit", &r.builds[i], &r.builds[j], false) {
                // Volumes 0.01 mm apart differ by design: only a split matters here.
                if f.class == "differs" && r.builds[i].0.status == Status::Valid && r.builds[j].0.status == Status::Valid {
                    continue;
                }
                if f.class == "topology" {
                    continue;
                }
                f.detail = format!("{} at e = {} / {}: {}", p.edit.kind, p.edit.values[i - 1], p.edit.values[j - 1], f.detail);
                out.push(f);
            }
        }
    }
    if let Some(ro) = &r.reordered
        && let Some(mut f) = compare("order", &r.builds[0], ro, false)
    {
        f.detail = format!("selection list reversed: {}", f.detail);
        out.push(f);
    }
    if let Some(mut f) = compare("cache", &r.builds[3], &r.warm, true) {
        f.detail = format!("cold / warm after the program: {}", f.detail);
        out.push(f);
    }
    out
}

pub fn run(args: &[String]) -> ExitCode {
    let has = |a: &str| args.iter().any(|x| x == a);
    let parse_seed = |s: &str| match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    };
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400);
    let seed = flag(args, "--seed").and_then(parse_seed).unwrap_or(0x5e90_0000 + days);
    let n: u64 = flag(args, "--n").and_then(|s| s.parse().ok()).unwrap_or(200);
    let cap = Duration::from_secs_f64(flag(args, "--cap").and_then(crate::reduce::parse_secs).unwrap_or(30.0));
    // `fillet outside` changes strategy when rounding all edges at once overruns half its time
    // budget (5 s): under load the same program then builds another valid result, which the
    // cache and edit relations would report as a difference. The builds get a budget near the
    // cap instead, so a result depends on the program only (seq 57 of seed 0x5e9b1: 28687 or
    // 28751 mm3 from run to run with the default budget; the same every time with this).
    if std::env::var_os("PLOCEUS_ROUND_BUDGET_S").is_none() {
        // SAFETY: set before any thread of this process is started; children inherit it.
        unsafe { std::env::set_var("PLOCEUS_ROUND_BUDGET_S", format!("{:.1}", cap.as_secs_f64() * 0.6)) };
    }
    let max_reduce: usize = flag(args, "--reduce").and_then(|s| s.parse().ok()).unwrap_or(5);
    let out_dir = PathBuf::from(flag(args, "--out").map(str::to_string).unwrap_or_else(|| format!("target/seqfuzz/{seed:x}")));
    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        eprintln!("cannot make {}: {e}", out_dir.display());
        return ExitCode::from(2);
    }
    let exe = pool::exe();
    let n_jobs = pool::jobs(args);
    let progs: Vec<(u64, Program, PathBuf)> = (0..n)
        .map(|i| {
            let p = generate(seed, i);
            (i, p, out_dir.join(format!("seq-{seed:x}-{i}.weave")))
        })
        .collect();
    for (_, p, path) in &progs {
        let _ = std::fs::write(path, &p.text);
        if let Some(r) = &p.reordered {
            let _ = std::fs::write(path.with_extension("reordered.weave"), r);
        }
    }
    eprintln!("ploceus seqfuzz: {n} programs of 3-20 operations, seed {seed:#x}, {n_jobs} at a time, in {}", out_dir.display());
    let parts = vec!["--parts".to_string()];
    let quiet = has("--quiet");
    let ran: Vec<Ran> = pool::map(
        &progs,
        n_jobs,
        |(_, p, path)| {
            let build = |file: &Path, sets: &[(String, f64)], extra: &[String]| {
                let (o, _, out) = pool::build_full(&exe, file, sets, true, cap, extra);
                (o, parse_parts(&out))
            };
            let mut builds = vec![build(path, &[], &parts)];
            for v in p.edit.values {
                builds.push(build(path, &[("e".into(), v)], &parts));
            }
            let reordered = p.reordered.as_ref().map(|_| build(&path.with_extension("reordered.weave"), &[], &parts));
            let warm_args = vec!["--parts".to_string(), "--after".to_string(), path.display().to_string()];
            let warm = build(path, &[("e".into(), p.edit.values[2])], &warm_args);
            Ran { builds, reordered, warm }
        },
        |k, (i, _, _), r| {
            if !quiet && r.builds.iter().any(|b| b.0.status.is_failure()) {
                eprintln!("  [{k}/{n}] seq {i}: {}", r.builds.iter().map(|b| status_word(&b.0)).collect::<Vec<_>>().join(", "));
            }
        },
    );

    // Counts: every build (the default and the three edits), as the corpus counts designs.
    let mut tally = Tally::default();
    let mut by_kind: BTreeMap<&str, (usize, usize, usize)> = BTreeMap::new();
    let mut by_len: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let mut codes: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures: Vec<(usize, usize, String)> = Vec::new();
    let mut rel: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    let mut gen_errors = 0usize;
    for (k, ((i, p, path), r)) in progs.iter().zip(&ran).enumerate() {
        for (j, (o, _)) in r.builds.iter().enumerate() {
            tally.total += 1;
            match o.status {
                Status::Valid => tally.valid += 1,
                Status::Refused => tally.refused += 1,
                Status::Timeout => tally.timeout += 1,
                _ => tally.failed += 1,
            }
            // A language error (E0xxx below E0400) is the generator writing a bad program.
            if o.codes.iter().any(|c| c.strip_prefix('E').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n < 400)) {
                gen_errors += 1;
            }
            for c in &o.codes {
                *codes.entry(c.clone()).or_default() += 1;
            }
            if o.status.is_failure() || o.status == Status::Timeout {
                failures.push((k, j, format!("{} seq {i}{}: {}: {}", path.display(), if j == 0 { String::new() } else { format!(" e={}", p.edit.values[j - 1]) }, o.status.word(), o.detail)));
            }
        }
        let st = &r.builds[0].0;
        let bucket = |c: &mut (usize, usize, usize)| match st.status {
            Status::Valid => c.0 += 1,
            Status::Refused => c.1 += 1,
            _ => c.2 += 1,
        };
        let mut seen = std::collections::BTreeSet::new();
        for kd in &p.kinds {
            if seen.insert(*kd) {
                bucket(by_kind.entry(kd).or_default());
            }
        }
        bucket(by_len.entry(format!("{:>2}-{:<2} ops", (p.ops - 1) / 5 * 5 + 1, (p.ops - 1) / 5 * 5 + 5)).or_default());
        for f in findings(p, r) {
            rel.entry((f.relation, f.class)).or_default().push(format!("{} seq {i}: {}", path.display(), f.detail));
            if f.failure() {
                failures.push((k, 0, format!("{} seq {i}: {} {}: {}", path.display(), f.relation, f.class, f.detail)));
            }
        }
    }
    println!("ploceus seqfuzz seed {seed:#x}: {n} programs, {} builds: {}", tally.total, tally.summary());
    if gen_errors > 0 {
        println!("  {gen_errors} builds stopped on a language error (the generator's fault: fix it)");
    }
    println!("by operation in the program (default build): valid / refused / failed");
    for (k, (v, r, f)) in &by_kind {
        println!("  {k:16} {v:5} {r:5} {f:5}");
    }
    for (k, (v, r, f)) in &by_len {
        println!("  {k:16} {v:5} {r:5} {f:5}");
    }
    let mut cs: Vec<_> = codes.into_iter().collect();
    cs.sort_by(|a, b| b.1.cmp(&a.1));
    println!("codes: {}", cs.iter().map(|(c, k)| format!("{c} x{k}")).collect::<Vec<_>>().join(", "));
    println!("relations:");
    for ((r, c), xs) in &rel {
        println!("  {r:6} {c:11} {:4}", xs.len());
        for x in xs.iter().take(6) {
            println!("      {x}");
        }
    }
    for (_, _, f) in &failures {
        println!("FAIL {f}");
    }
    // Reduce the failures to minimal designs.
    let mut reduced = 0;
    // One reduction per program: its builds at the edit values usually fail the same way, and
    // each would overwrite the same `<name>.reduced.weave` while using up `--reduce`.
    let mut done = std::collections::BTreeSet::new();
    for (k, j, _) in &failures {
        if reduced >= max_reduce {
            break;
        }
        if !done.insert(*k) {
            continue;
        }
        let (i, p, path) = &progs[*k];
        let o = &ran[*k].builds[*j].0;
        let keep = match o.status {
            Status::Invalid | Status::Empty => "invalid".to_string(),
            Status::Crashed => "panic".to_string(),
            Status::Timeout => "timeout".to_string(),
            Status::Unexplained => o.codes.first().cloned().unwrap_or_else(|| "invalid".into()),
            _ => continue,
        };
        // The build that failed, with its edit value written in.
        let src = if *j == 0 { p.text.clone() } else { p.text.replace(&p.text.lines().find(|l| l.starts_with("param e")).unwrap_or("").to_string(), &format!("param e = {} in -1000..1000", p.edit.values[j - 1])) };
        let failing = path.with_extension(format!("fail{j}.weave"));
        let _ = std::fs::write(&failing, &src);
        let small = path.with_extension("reduced.weave");
        let st = std::process::Command::new(&exe).arg("reduce").arg(&failing).args(["--keep", &keep, "-o"]).arg(&small).args(["--time", "120s", "--jobs", "2"]).output();
        match st {
            Ok(o) if small.exists() => println!("reduced seq {i} ({keep}): {}\n{}", small.display(), String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("")),
            Ok(o) => println!("could not reduce seq {i} ({keep}): {}", String::from_utf8_lossy(&o.stdout).lines().chain(String::from_utf8_lossy(&o.stderr).lines()).next().unwrap_or("").to_string()),
            Err(e) => println!("could not run reduce: {e}"),
        }
        reduced += 1;
    }
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    let ok = super::baseline_and_record(&root, args, "seqfuzz", &format!("seq:{n}"), &tally);
    if failures.is_empty() && ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_repeat_and_vary() {
        let a = generate(7, 3);
        assert_eq!(a.text, generate(7, 3).text);
        assert_ne!(a.text, generate(7, 4).text);
        for i in 0..200 {
            let p = generate(0x5eed, i);
            assert!((3..=21).contains(&p.ops), "{}", p.ops);
            assert!(p.text.contains("param e ="), "{}", p.text);
            assert!(!p.edit.kind.is_empty());
        }
    }

    /// Every generated program parses and refers only to names it made: a language error
    /// would be the generator's fault, not the kernel's.
    #[test]
    fn programs_are_well_formed() {
        for i in 0..40 {
            let p = generate(0x5eed, i);
            let m = ploceus_eval::evaluate(&p.text);
            let lang: Vec<_> = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error && d.code.strip_prefix('E').and_then(|n| n.parse::<u32>().ok()).is_some_and(|n| n < 400)).collect();
            assert!(lang.is_empty(), "program {i}: {:?}\n{}", lang.iter().map(|d| format!("{} {}", d.code, d.message)).collect::<Vec<_>>(), p.text);
        }
    }
}
