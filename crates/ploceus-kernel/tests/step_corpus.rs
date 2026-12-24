//! External STEP corpus runner (opt-in via `PLOCEUS_STEP_CORPUS=<dir>`).
//!
//! Run with:
//!   PLOCEUS_STEP_CORPUS=/path/to/dir cargo test --profile iter -p ploceus-kernel step_corpus:: -- --ignored --nocapture

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("step") || x.eq_ignore_ascii_case("stp")) {
            out.push(p);
        }
    }
}

fn bucket_error(msg: &str) -> String {
    // Normalize instance ids and numbers for grouping.
    let mut out = String::new();
    let chars: Vec<char> = msg.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            out.push_str("#N");
            i += 1;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            continue;
        }
        if (chars[i].is_ascii_digit() || chars[i] == '-') && i + 1 < chars.len() && (chars[i + 1].is_ascii_digit() || chars[i + 1] == '.') {
            out.push('X');
            i += 1;
            while i < chars.len() && (chars[i].is_ascii_digit() || matches!(chars[i], '.' | 'e' | 'E' | '-' | '+')) {
                i += 1;
            }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    if out.len() > 120 {
        out.truncate(120);
    }
    out
}

#[test]
#[ignore]
fn run_external_corpus() {
    let root = match std::env::var("PLOCEUS_STEP_CORPUS") {
        Ok(s) if !s.is_empty() => PathBuf::from(s),
        _ => {
            eprintln!("Set PLOCEUS_STEP_CORPUS to a directory of STEP files");
            return;
        }
    };
    let only = std::env::var("PLOCEUS_STEP_ONLY").ok();
    let test_bool = std::env::var("PLOCEUS_STEP_BOOL").is_ok();
    let test_mesh = std::env::var("PLOCEUS_STEP_MESH").is_ok();
    let mut files = Vec::new();
    collect(&root, &mut files);
    if let Some(f) = &only {
        files.retain(|p| p.to_string_lossy().contains(f));
    }
    let mut ok = 0usize;
    let mut ok_clean = 0usize;
    let mut ok_healed = 0usize;
    let mut fail = 0usize;
    let mut mesh_fail = 0usize;
    let mut bool_fail = 0usize;
    let mut buckets: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut fails: Vec<(String, String)> = Vec::new();
    let mut healed_summary: BTreeMap<String, usize> = BTreeMap::new();
    let mut slow_files: Vec<(f64, String, usize)> = Vec::new();

    for p in &files {
        let rel = p.strip_prefix(&root).unwrap_or(p).display().to_string();
        let Ok(bytes) = std::fs::read(p) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let t0 = Instant::now();
        let res = std::panic::catch_unwind(|| {
            ploceus_kernel::step_read::read_step(&text)
        });
        let dt = t0.elapsed().as_secs_f64();
        match res {
            Ok(Ok(imp)) => {
                ok += 1;
                if imp.healed.is_empty() {
                    ok_clean += 1;
                } else {
                    ok_healed += 1;
                    for h in &imp.healed {
                        let key = bucket_error(h);
                        *healed_summary.entry(key).or_default() += 1;
                    }
                }
                if dt > 0.5 {
                    slow_files.push((dt, rel.clone(), imp.body.faces.len()));
                }
                if test_mesh {
                    let m = ploceus_kernel::tessellate(&imp.body, &ploceus_kernel::MeshParams::default());
                    if !m.is_watertight() {
                        mesh_fail += 1;
                        let oe = m.open_edges();
                        let mut by_face: BTreeMap<u32, usize> = BTreeMap::new();
                        for (_, _, f) in &oe {
                            *by_face.entry(f.0).or_default() += 1;
                        }
                        let top: Vec<String> = by_face.iter().take(6).map(|(f, n)| {
                            let s = &imp.body.surfaces[imp.body.faces[*f as usize].surface.ix()];
                            format!("f{f}({}):{n}", s.kind())
                        }).collect();
                        println!("MESH_NOT_WATERTIGHT {rel} ({} faces, {} tris, {} open edges: {})", imp.body.faces.len(), m.triangles.len(), oe.len(), top.join(", "));
                    }
                }
                if test_bool {
                    if let Some((lo, hi)) = imp.body.bounds() {
                        let c = (lo + hi) * 0.5;
                        let sz = hi - lo;
                        let r = sz.x.min(sz.y).min(sz.z) * 0.15;
                        if r > 0.05 {
                            let tool = ploceus_kernel::extrude(
                                &ploceus_geom::Frame::WORLD.offset(ploceus_geom::v3(c.x, c.y, lo.z - 1.0)),
                                &ploceus_kernel::Profile::circle(r, "t"),
                                sz.z + 2.0,
                                &ploceus_kernel::ExtrudeNames::new("t"),
                            );
                            if let Ok(tool) = tool {
                                if let Err(e) = ploceus_kernel::boolean(&imp.body, &tool, ploceus_kernel::BoolOp::Subtract) {
                                    bool_fail += 1;
                                    let nums: Vec<String> = e.fault.numbers.iter().map(|(k, v)| format!("{k}={v:.3e}")).collect();
                                    let extra = e.fault.entities.iter().find_map(|ent| {
                                        let fid = ent.face?;
                                        let f = imp.body.faces.get(fid.ix())?;
                                        let s = &imp.body.surfaces[f.surface.ix()];
                                        let nt: Vec<String> = f.loops.iter().map(|&l| {
                                            let lp = &imp.body.loops[l.ix()];
                                            format!("{}(sense={},edges={})", lp.coedges.len(), f.sense, lp.coedges.iter().map(|&ce| format!("e{}:{}", imp.body.coedges[ce.ix()].edge.0, if imp.body.coedges[ce.ix()].forward { "+" } else { "-" })).collect::<Vec<_>>().join(","))
                                        }).collect();
                                        Some(format!(" [{} f={} loops={}]", s.kind(), fid.0, nt.join(" | ")))
                                    }).unwrap_or_default();
                                    if nums.is_empty() {
                                        println!("BOOL_FAIL {rel}: {}{extra}", e.message);
                                    } else {
                                        println!("BOOL_FAIL {rel}: {} ({}){extra}", e.message, nums.join(", "));
                                    }
                                }
                            }
                        }
                    }
                }
                println!(
                    "OK   {rel} ({:.2}s, {} solids, {} faces, vol={:.2}, healed={})",
                    dt,
                    imp.solids,
                    imp.body.faces.len(),
                    ploceus_kernel::mass_props(&imp.body).volume,
                    if imp.healed.is_empty() { "-".to_string() } else { imp.healed.join("; ") }
                );
            }
            Ok(Err(e)) => {
                fail += 1;
                let msg = format!("{:?}: {}", e.fault.kind, e.message);
                let b = bucket_error(&msg);
                buckets.entry(b).or_default().push(rel.clone());
                fails.push((rel.clone(), msg));
                println!("FAIL {rel} ({:.2}s): {:?}: {}", dt, e.fault.kind, e.message);
            }
            Err(_) => {
                fail += 1;
                buckets.entry("PANIC".into()).or_default().push(rel.clone());
                fails.push((rel.clone(), "PANIC".into()));
                println!("PANIC {rel} ({:.2}s)", dt);
            }
        }
    }
    println!("\n=== SUMMARY ===");
    println!("total={} ok={} (clean={}, healed={}) fail={} ({:.1}% pass)", files.len(), ok, ok_clean, ok_healed, fail, if files.is_empty() { 0.0 } else { 100.0 * ok as f64 / files.len() as f64 });
    if test_mesh {
        println!("mesh_not_watertight={mesh_fail}");
    }
    if test_bool {
        println!("bool_fail={bool_fail}");
    }
    println!("\n=== FAILURE BUCKETS (sorted by count) ===");
    let mut bs: Vec<_> = buckets.into_iter().collect();
    bs.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
    for (k, v) in bs {
        println!("{:3}x  {k}", v.len());
        for ex in v.iter().take(3) {
            println!("       e.g. {ex}");
        }
    }
    if !slow_files.is_empty() {
        slow_files.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!("\n=== SLOW (>0.5s) ===");
        for (dt, r, nf) in slow_files.iter().take(10) {
            println!("  {dt:.2}s  {r} ({nf} faces)");
        }
    }
}
