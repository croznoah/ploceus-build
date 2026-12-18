//! panda: build Panda designs from the command line.
//!
//!   panda build <file.panda> [--stl <dir>] [--json]   build, print the digest (or JSON), optionally write STL per part
//!   panda check <file.panda>                 parse and check only
//!   panda render <file.panda> <out.png> [--top]  build and write a shaded preview of every part

mod view;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: panda build <file.panda> [--stl <dir>] [--json]\n       panda check <file.panda>\n       panda render <file.panda> <out.png> [--top]";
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
            let model = panda_eval::evaluate(&src);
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
                    let mesh = panda_kernel::tessellate(b, &panda_kernel::MeshParams::default());
                    let out = dir.join(format!("{}.stl", p.name));
                    match std::fs::File::create(&out).and_then(|mut f| panda_kernel::stl::write_stl(&mesh, &p.name, &mut f)) {
                        Ok(()) => println!("wrote {} ({} triangles)", out.display(), mesh.triangles.len()),
                        Err(e) => eprintln!("cannot write {}: {e}", out.display()),
                    }
                }
            }
            if model.errors() > 0 { ExitCode::FAILURE } else { ExitCode::SUCCESS }
        }
        "render" => {
            let Some(out) = args.get(2) else {
                eprintln!("{usage}");
                return ExitCode::from(2);
            };
            let model = panda_eval::evaluate(&src);
            print!("{}", panda_eval::digest(&model, &src, &name));
            let parts: Vec<(&str, &panda_kernel::Body)> = model.parts.iter().filter_map(|p| p.body.as_ref().map(|b| (p.name.as_str(), b))).collect();
            if parts.is_empty() {
                eprintln!("nothing to render");
                return ExitCode::FAILURE;
            }
            let (w, h) = (1400, 700);
            let top = args.iter().any(|a| a == "--top");
            let img = view::png(&view::render(&parts, w, h, top), w, h);
            if let Err(e) = std::fs::write(out, img) {
                eprintln!("cannot write {out}: {e}");
                return ExitCode::from(2);
            }
            println!("wrote {out}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{usage}");
            ExitCode::from(2)
        }
    }
}
