//! panda: build Panda designs from the command line.
//!
//!   panda build <file.panda> [--stl <dir>] [--json]   build, print the digest (or JSON), optionally write STL per part
//!   panda build <file.panda> [--step out.step] [--3mf out.3mf] [--with-reference]   exact STEP / 3MF for printing
//!   panda build <file.panda> --look [out.png]  build, print the digest and draw the views (default look.png)
//!   panda check <file.panda>                 parse and check only
//!   panda probe <file.panda> x,y,z ...       say whether each point is inside a part
//!   panda drawing <file.panda> <out.svg> [--part p] [--sheet A4|A3] [--png]
//!                                            2D engineering drawing per part (out-<part>.svg if several)
//!   panda render <file.panda> <out.png> [--view v] [--section x=0] [--highlight f,g] [--part p]
//!                                            build and draw four labelled views (or one)

mod drawing;
mod export;
mod font;
mod probe;
mod view;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `build --look [out.png]`: build, print the digest and draw the views in one call (the
    // check an agent runs after every change), the same as `render` to look.png.
    if args.first().is_some_and(|c| c == "build")
        && let Some(i) = args.iter().position(|a| a == "--look")
    {
        let out = args.get(i + 1).filter(|a| !a.starts_with("--") && a.ends_with(".png")).cloned();
        args.remove(i);
        let out = match out {
            Some(o) => {
                args.remove(i);
                o
            }
            None => "look.png".to_string(),
        };
        args[0] = "render".into();
        args.insert(2, out);
    }
    let usage = "usage: panda build <file.panda> [--stl <dir>] [--step <out.step>] [--3mf <out.3mf>] [--with-reference] [--json]\n       panda build <file.panda> --look [out.png] [render options]\n       panda check <file.panda>\n       panda probe <file.panda> x,y,z [x,y,z ...]\n       panda render <file.panda> <out.png> [--view iso|front|back|left|right|top|bottom] [--section x=0] [--highlight feature,...] [--part name] [--apart] [--pose part=value,...]\n       panda drawing <file.panda> <out.svg> [--part name] [--sheet A4|A3] [--png]";
    let (Some(cmd), Some(path)) = (args.first(), args.get(1)) else {
        eprintln!("{usage}");
        return ExitCode::from(2);
    };
    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let name = Path::new(path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned());
    match cmd.as_str() {
        "check" => {
            let (_, diags) = panda_lang::check(&src);
            for d in &diags {
                print!("{}", d.render(&src, &name));
            }
            if diags.iter().any(|d| d.severity == panda_lang::Severity::Error) {
                return ExitCode::FAILURE;
            }
            println!("ok");
            ExitCode::SUCCESS
        }
        "build" => {
            let model = panda_eval::evaluate_in(&src, std::path::Path::new(path.as_str()).parent());
            if args.iter().any(|a| a == "--json") {
                print!("{}", panda_eval::json(&model));
            } else {
                print!("{}", panda_eval::digest(&model, &src, &name));
            }
            if let Some(i) = args.iter().position(|a| a == "--stl") {
                let Some(dir) = args.get(i + 1).map(PathBuf::from) else {
                    eprintln!("--stl needs a directory");
                    return ExitCode::from(2);
                };
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    eprintln!("cannot create {}: {e}", dir.display());
                    return ExitCode::from(2);
                }
                for p in &model.parts {
                    let Some(b) = &p.body else { continue };
                    // Reference parts stand for things that already exist: not printed.
                    if p.reference {
                        println!("skipped {} (reference part, not printed)", p.name);
                        continue;
                    }
                    let mesh = panda_kernel::tessellate(b, &panda_kernel::MeshParams::default());
                    let out = dir.join(format!("{}.stl", p.name));
                    match std::fs::File::create(&out).and_then(|mut f| panda_kernel::stl::write_stl(&mesh, &p.name, &mut f)) {
                        Ok(()) => println!("wrote {} ({} triangles)", out.display(), mesh.triangles.len()),
                        Err(e) => eprintln!("cannot write {}: {e}", out.display()),
                    }
                }
            }
            if let Err(e) = export::run(&model, &args) {
                eprintln!("{e}");
                return ExitCode::from(2);
            }
            if model.errors() > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
        }
        "render" => {
            let Some(out) = args.get(2).filter(|a| !a.starts_with("--")) else {
                eprintln!("{usage}");
                return ExitCode::from(2);
            };
            let opt = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
            let model = panda_eval::evaluate_in(&src, std::path::Path::new(path.as_str()).parent());
            print!("{}", panda_eval::digest(&model, &src, &name));
            let only = opt("--part");
            // `--pose lid=90,drawer=40`: jointed parts drawn moved to those joint values.
            let mut posed: Vec<Option<panda_kernel::Body>> = vec![None; model.parts.len()];
            if let Some(spec) = opt("--pose") {
                for item in spec.split(',') {
                    let Some((pn, v)) = item.split_once('=') else { continue };
                    let (Some(j), Ok(v)) = (model.joints.iter().find(|j| j.part == pn.trim()), v.trim().parse::<f64>()) else {
                        eprintln!("--pose {item}: no joint for that part in an `assembly` block, or not a number");
                        continue;
                    };
                    if let Some(k) = model.parts.iter().position(|p| p.name == j.part)
                        && let Some(b) = &model.parts[k].body
                    {
                        posed[k] = Some(b.placed(&j.pose(v)));
                    }
                }
            }
            let parts: Vec<view::Part> = model
                .parts
                .iter()
                .zip(&posed)
                .filter(|(p, _)| only.as_ref().is_none_or(|o| *o == p.name))
                .filter_map(|(p, moved)| moved.as_ref().or(p.body.as_ref()).map(|b| view::Part { name: p.name.as_str(), body: b, reference: p.reference }))
                .collect();
            if parts.is_empty() {
                eprintln!("{}", if only.is_some() { "no such part (or it did not build)" } else { "nothing to render" });
                return ExitCode::FAILURE;
            }
            let views = if args.iter().any(|a| a == "--top") {
                vec![view::View::Top]
            } else if let Some(v) = opt("--view") {
                match view::View::parse(&v) {
                    Some(v) => vec![v],
                    None => {
                        eprintln!("--view is one of iso, front, back, left, right, top, bottom");
                        return ExitCode::from(2);
                    }
                }
            } else {
                vec![view::View::Iso, view::View::Front, view::View::Right, view::View::Top]
            };
            let section = match opt("--section") {
                None => None,
                Some(s) => match view::Section::parse(&s) {
                    Some(s) => Some(s),
                    None => {
                        eprintln!("--section is like x=0, y=12.5 or z=20");
                        return ExitCode::from(2);
                    }
                },
            };
            let highlight: Vec<String> = opt("--highlight").map(|h| h.split(',').map(|s| s.trim().to_string()).collect()).unwrap_or_default();
            let apart = args.iter().any(|a| a == "--apart");
            let mut header = String::new();
            if parts.len() == 1 {
                let (lo, hi) = parts[0].body.bounds().unwrap_or_default();
                header += &format!(
                    "{}  X {} TO {}  Y {} TO {}  Z {} TO {}",
                    parts[0].name.to_uppercase(),
                    view::num(lo.x),
                    view::num(hi.x),
                    view::num(lo.y),
                    view::num(hi.y),
                    view::num(lo.z),
                    view::num(hi.z)
                );
            } else if apart {
                header += &format!("{} PARTS SIDE BY SIDE (NOT WHERE THEY ARE)", parts.len());
            } else {
                let colours = view::colour_names(&parts);
                let names: Vec<String> = parts
                    .iter()
                    .zip(&colours)
                    .map(|(p, c)| format!("{}{} {c}", p.name.to_uppercase(), if p.reference { " (REFERENCE)" } else { "" }))
                    .collect();
                header += &format!("ASSEMBLED: {}", names.join(", "));
            }
            if let Some(s) = &section {
                header += &format!("   {}", s.label());
            }
            if !highlight.is_empty() {
                header += &format!("   ORANGE: {}", highlight.join(", ").to_uppercase());
            }
            let img = view::render(&parts, &views, &view::Options { section, highlight, header, apart });
            if let Err(e) = std::fs::write(out, img.to_png()) {
                eprintln!("cannot write {out}: {e}");
                return ExitCode::from(2);
            }
            let what = if views.len() == 1 { "1 view" } else { "4 views" };
            println!("wrote {out} ({what})");
            ExitCode::SUCCESS
        }
        "drawing" => drawing::run(&args, &src, path, &name),
        "probe" => {
            // panda probe <file> x,y,z [x,y,z ...]: is each point inside a part's material?
            let model = panda_eval::evaluate_in(&src, std::path::Path::new(path.as_str()).parent());
            if model.errors() > 0 {
                println!("note: the design has errors; probing what was built");
            }
            let pts: Vec<(String, panda_geom::Vec3)> = args[2..]
                .iter()
                .filter(|a| !a.starts_with("--"))
                .filter_map(|a| {
                    let v: Vec<f64> = a.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                    (v.len() == 3).then(|| (a.clone(), panda_geom::v3(v[0], v[1], v[2])))
                })
                .collect();
            if pts.is_empty() {
                eprintln!("usage: panda probe <file.panda> x,y,z [x,y,z ...]");
                return ExitCode::from(2);
            }
            let meshes: Vec<(&str, panda_kernel::Mesh)> = model
                .parts
                .iter()
                .filter_map(|p| p.body.as_ref().map(|b| (p.name.as_str(), panda_kernel::tessellate(b, &panda_kernel::MeshParams { chord_tol: 0.002, max_angle: 0.05 }))))
                .collect();
            for (text, p) in &pts {
                let mut hits = Vec::new();
                let mut on = Vec::new();
                for (name, m) in &meshes {
                    match probe::classify(m, *p) {
                        probe::Where::Inside => hits.push(*name),
                        probe::Where::Surface => on.push(*name),
                        probe::Where::Outside => {}
                    }
                }
                let what = if !on.is_empty() {
                    format!("on the surface of {}", on.join(", "))
                } else if !hits.is_empty() {
                    format!("inside {}", hits.join(", "))
                } else {
                    "empty (outside every part)".to_string()
                };
                println!("{text}: {what}");
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{usage}");
            ExitCode::from(2)
        }
    }
}
