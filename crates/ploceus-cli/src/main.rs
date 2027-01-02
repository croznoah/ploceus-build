//! ploceus: build Ploceus designs from the command line. The commands and their options are in `CLI`
//! (and `DEV`, for developers), below: `--help`, `ploceus docs cli` and what a wrong command says all
//! come from there.

mod design;
mod docs;
mod drawing;
use ploceus_eval::edit;
mod edit_cmd;
mod export;
mod font;
mod gate;
mod hardware;
mod limit;
mod history;
mod import;
mod mcp;
mod mcp_edit;
mod png_fit;
mod probe;
mod split;
mod explore;
mod explain;
mod reduce;
mod validation;
mod view;
mod warm;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    // `ploceus build … | head`: who reads the output has had enough, which is no fault of ours.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        let said = p.payload().downcast_ref::<String>().is_some_and(|s| s.contains("failed printing to std") && s.contains("roken pipe"));
        if said {
            std::process::exit(141);
        }
        hook(p);
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(text) = help(&args) {
        print!("{text}");
        return ExitCode::SUCCESS;
    }
    match args.first().map(String::as_str) {
        Some(warm::SERVE) => return warm::serve(&args[1..]),
        Some("warm") => return warm::command(&args[1..]),
        _ => {}
    }
    if args.first().is_some_and(|c| c == "mcp") {
        warm::stays();
        return mcp::serve();
    }
    if args.first().is_some_and(|c| c == "import") {
        return import::run(&args[1..]);
    }
    if args.first().is_some_and(|c| c == "hardware") {
        return hardware::run(&args[1..]);
    }
    // Debugging tools (docs/agent-dev.md).
    match args.first().map(String::as_str) {
        Some("reduce") => return reduce::run(&args[1..]),
        Some("explain") => return explain::run(&args[1..]),
        // The agent shell's picture shrink (ui/agent/workbench.py).
        Some("png-fit") => return png_fit::run(&args[1..]),
        _ => {}
    }
    if let Some(code) = validation::dispatch(&args) {
        return code;
    }
    let (mut out, mut err) = (String::new(), String::new());
    let code = warm::cli(args, &mut out, &mut err);
    print!("{out}");
    eprint!("{err}");
    code
}

/// `ploceus --help`, `ploceus help [cmd]`, `ploceus <cmd> --help` / `-h`: the command's usage from
/// `ploceus docs cli`, never a run (`ploceus corpus --help` used to start the whole corpus).
fn help(args: &[String]) -> Option<String> {
    let first = args.first().map(String::as_str);
    let asked = matches!(first, Some("help" | "--help" | "-h")) || args.iter().any(|a| a == "--help" || a == "-h");
    if !asked {
        return None;
    }
    let cmd = args.iter().map(String::as_str).find(|a| !matches!(*a, "help" | "--help" | "-h"));
    Some(match cmd {
        None => CLI.to_string(),
        Some("dev") => DEV.to_string(),
        Some(cmd) => usage(cmd).unwrap_or_else(|| no_command(cmd)),
    })
}

/// A command's lines of the reference: `  ploceus <cmd> ...` and the indented lines that continue it.
fn usage(cmd: &str) -> Option<String> {
    let mut out = String::new();
    let mut inside = false;
    for line in CLI.lines().chain(DEV.lines()) {
        let t = line.trim_start();
        if t.starts_with("ploceus ") {
            inside = t.split(['|', ' ']).nth(1) == Some(cmd);
        } else if !line.starts_with("    ") {
            inside = false;
        }
        if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The names of the commands a reference lists.
fn commands(of: &'static str) -> Vec<&'static str> {
    let mut all: Vec<&str> = of.lines().filter_map(|l| l.strip_prefix("  ploceus ")?.split(' ').next()).collect();
    all.dedup();
    all
}

fn no_command(cmd: &str) -> String {
    let near = ploceus_lang::diag::suggest(cmd, commands(CLI).into_iter().chain(commands(DEV))).map(|s| format!("did you mean `{s}`? ")).unwrap_or_default();
    format!("ploceus has no command `{cmd}`: {near}it has {} (`ploceus <command> --help`; `ploceus help dev` for developers')\n", commands(CLI).join(", "))
}

/// What was wrong with how a command was written, and how it is written.
fn misused(cmd: &str, what: &str) -> String {
    format!("{what}\n{}", usage(cmd).unwrap_or_default())
}

/// `--pose lid=90,crank=max`: each part where those joint values put it (none for a part that
/// does not move). Nested joints compose in their parent's posed frame, each closed loop is
/// solved from the one of its joints named, and followers follow; the joints moved besides
/// those named are written to `o`.
fn posed_bodies(model: &ploceus_eval::Model, spec: &str, o: &mut String) -> Result<Vec<Option<ploceus_kernel::Body>>, String> {
    let frames = posed_frames(model, spec, o)?;
    Ok(model.parts.iter().zip(frames).map(|(p, f)| p.body.as_ref().zip(f).map(|(b, f)| b.placed(&f))).collect())
}

/// How far each part moves for the same `--pose` (none: it stays).
fn posed_frames(model: &ploceus_eval::Model, spec: &str, o: &mut String) -> Result<Vec<Option<ploceus_geom::Frame>>, String> {
    use std::fmt::Write;
    let all = ploceus_eval::loops::read_pose(model, spec).map_err(|e| format!("--pose {spec}: {e}"))?;
    let named = spec.split(',').filter(|i| i.contains('=')).count();
    if named > 0 {
        let _ = writeln!(o, "(posed for the picture only: checks, notes, warnings and the hardware between parts are of the design as modelled)");
    }
    if all.len() > named {
        // As numbers (`min` / `max` read as the range's ends).
        let show = ploceus_eval::loops::told_pose;
        let _ = writeln!(o, "posed {}; moved with it: {}", show(&all[..named.min(all.len())]), show(&all[named..]));
    }
    let values: std::collections::HashMap<&str, f64> = all.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    let mut posed: Vec<Option<ploceus_geom::Frame>> = vec![None; model.parts.len()];
    if !values.is_empty() {
        for j in &model.joints {
            let xf = ploceus_eval::motion::world_pose(&model.joints, &j.part, &values);
            for name in std::iter::once(&j.part).chain(&j.carries) {
                if let Some(k) = model.parts.iter().position(|p| p.name == *name) {
                    posed[k] = Some(xf);
                }
            }
        }
    }
    Ok(posed)
}

/// The options each command takes. A flag another command takes is named with those commands,
/// so `probe --pose` or `build --pose` is not silently ignored.
const BUILD_FLAGS: &[&str] = &["--stl", "--step", "--3mf", "--dxf", "--bom", "--as-modelled", "--with-reference", "--allow-partial", "--allow-invalid", "--json", "--look", "--set", "--detail", "--budget", "--strict"];
const RENDER_FLAGS: &[&str] = &["--view", "--azimuth", "--elevation", "--section", "--highlight", "--part", "--apart", "--pose", "--style", "--review", "--max-dim", "--at", "--zoom", "--then", "--set", "--detail", "--budget"];
const COMMAND_FLAGS: &[(&str, &[&str])] = &[
    ("build", BUILD_FLAGS),
    ("check", &["--set"]),
    ("test", &["--set", "--again", "--time"]),
    ("probe", &["--set", "--pose"]),
    ("render", RENDER_FLAGS),
    ("drawing", &["--part", "--sheet", "--png", "--set"]),
];

/// An option the command does not take: the message saying so and which commands take it.
fn unknown_flag(args: &[String]) -> Option<String> {
    let cmd = args.first()?;
    let (_, allowed) = COMMAND_FLAGS.iter().find(|(c, _)| c == cmd)?;
    // `build --look` takes the render options too.
    let look = cmd == "build" && args.iter().any(|a| a == "--look");
    let bad = args.iter().skip(1).find(|a| a.starts_with("--") && a.len() > 2 && !allowed.contains(&a.as_str()) && !(look && RENDER_FLAGS.contains(&a.as_str())))?;
    let takers: Vec<&str> = COMMAND_FLAGS.iter().filter(|(_, f)| f.contains(&bad.as_str())).map(|(c, _)| *c).collect();
    let mut list: Vec<&str> = allowed.to_vec();
    if look {
        list.extend(RENDER_FLAGS.iter().filter(|f| !allowed.contains(f)));
    }
    Some(if takers.is_empty() {
        let hint = ploceus_lang::diag::suggest(bad, list.iter().copied()).map(|s| format!("did you mean {s}? ")).unwrap_or_default();
        format!("`ploceus {cmd}` has no option {bad}: {hint}its options are {}", list.join(" "))
    } else {
        format!("`ploceus {cmd}` does not take {bad}: {bad} is an option of `ploceus {}`", takers.join("` and `ploceus "))
    })
}

/// The options that take a value (the next argument).
const VALUE_FLAGS: &[&str] = &["--stl", "--step", "--3mf", "--dxf", "--bom", "--set", "--detail", "--budget", "--pose", "--view", "--azimuth", "--elevation", "--section", "--highlight", "--part", "--style", "--max-dim", "--at", "--zoom", "--sheet", "--time"];

/// `--pose=crank=30`: the same as `--pose crank=30` (an option of the command's, split at its
/// first `=`).
fn split_eq(args: &mut Vec<String>) {
    let Some((_, allowed)) = args.first().and_then(|c| COMMAND_FLAGS.iter().find(|(k, _)| k == c)) else { return };
    let mut i = 1;
    while i < args.len() {
        if let Some((f, v)) = args[i].split_once('=')
            && f.starts_with("--")
            && (allowed.contains(&f) || RENDER_FLAGS.contains(&f))
        {
            let (f, v) = (f.to_string(), v.to_string());
            args[i] = f;
            args.insert(i + 1, v);
            i += 1;
        }
        i += 1;
    }
}

/// An argument that is neither an option, an option's value nor one the command takes in its
/// place (`ploceus build a.weave out.stl`, `ploceus render a.weave -o v.png`): said, not ignored.
fn stray_arg(args: &[String]) -> Option<String> {
    let cmd = args.first()?.as_str();
    let (_, allowed) = COMMAND_FLAGS.iter().find(|(c, _)| *c == cmd)?;
    // The design file, and for render and drawing the image or drawing written.
    let mut takes = match cmd {
        "build" | "check" => 1,
        // (Its other words name checks.)
        "test" => return None,
        "render" | "drawing" => 2,
        _ => return None,
    };
    let mut seen = 0;
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--then" && (cmd == "render" || args.iter().any(|x| x == "--look")) {
            // More views from the same build: each names its image.
            takes += 1;
            if args[i..].iter().any(|x| x == "--set") {
                return Some("`--set` is for the whole build, and all its pictures: put it before the first `--then`, or draw the design at another size with a command of its own (`ploceus render design.weave c.png --set wall=3`)".into());
            }
        } else if VALUE_FLAGS.contains(&a) {
            i += 1;
        } else if a == "--look" {
            if args.get(i + 1).is_some_and(|n| !n.starts_with("--") && n.ends_with(".png")) {
                i += 1;
            }
        } else if a.starts_with("--") {
        } else if a.len() > 1 && a.starts_with('-') && a[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            let hint = match (cmd, a) {
                ("render" | "drawing", "-o") => format!(" (the file written is the second argument: `ploceus {cmd} <file.weave> <out>`)"),
                (_, "-o") => " (files are written with --stl <dir>, --step <out.step>, --3mf <out.3mf>, --dxf <dir>, --look <out.png>)".to_string(),
                _ => ploceus_lang::diag::suggest(&format!("-{a}"), allowed.iter().copied()).map(|s| format!(" (did you mean {s}?)")).unwrap_or_default(),
            };
            return Some(format!("`ploceus {cmd}` has no option {a}{hint}: its options are {}", allowed.join(" ")));
        } else {
            seen += 1;
            if seen > takes {
                let hint = match a.rsplit('.').next().unwrap_or("") {
                    _ if cmd == "render" => " (more views from the same build: `--then <out2.png> [options]`)".to_string(),
                    _ if takes == 2 => String::new(),
                    "stl" => " (STL files: `--stl <dir>`)".to_string(),
                    "dxf" => " (flat patterns: `--dxf <dir>`)".to_string(),
                    "step" | "stp" => format!(" (STEP: `--step {a}`)"),
                    "3mf" => format!(" (3MF: `--3mf {a}`)"),
                    "png" => format!(" (build and draw the views: `--look {a}`)"),
                    "weave" => " (one design per call)".to_string(),
                    _ => String::new(),
                };
                let what = if takes == 2 { "the design and the file it writes" } else { "one design file" };
                return Some(format!("`ploceus {cmd}` takes {what}: `{a}` is not an option or an option's value{hint}"));
            }
        }
        i += 1;
    }
    None
}

/// The files a build was asked for (`--stl`, `--step`, `--3mf`, `--dxf`, `--bom`): whether a part was
/// left out of them, or how the command ends when they could not be written.
fn write_files(model: &ploceus_eval::Model, args: &[String], o: &mut String, ew: &mut String) -> Result<bool, ExitCode> {
    use std::fmt::Write;
    let exporting = ["--stl", "--step", "--3mf", "--dxf"].iter().any(|f| args.iter().any(|a| a == f));
    if exporting && model.errors() > 0 && !args.iter().any(|a| a == "--allow-partial") {
        let _ = writeln!(ew, "not exported: the build has {} error{}, so what failed is missing from the files. Fix it, or add --allow-partial to export what was built", model.errors(), if model.errors() == 1 { "" } else { "s" });
        return Err(ExitCode::FAILURE);
    }
    if let Some(i) = args.iter().position(|a| a == "--bom") {
        let Some(out) = args.get(i + 1).filter(|a| !a.starts_with("--")) else {
            let _ = writeln!(ew, "--bom needs a file to write, like parts.csv");
            return Err(ExitCode::from(2));
        };
        match std::fs::write(out, ploceus_eval::hardware::csv(model)) {
            Ok(()) => {
                let _ = writeln!(o, "wrote {out} (parts list)");
            }
            Err(e) => {
                let _ = writeln!(ew, "cannot write {out}: {e}");
                return Err(ExitCode::FAILURE);
            }
        }
    }
    // Parts whose mesh or solid failed validation and were left out of the files.
    let mut refused = false;
    if let Some(i) = args.iter().position(|a| a == "--stl") {
        let Some(dir) = args.get(i + 1).map(PathBuf::from) else {
            let _ = writeln!(ew, "--stl needs a directory");
            return Err(ExitCode::from(2));
        };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            let _ = writeln!(ew, "cannot create {}: {e}", dir.display());
            return Err(ExitCode::from(2));
        }
        for p in &model.parts {
            let Some(b) = &p.body else { continue };
            // Reference parts stand for things that already exist: not printed.
            if p.given {
                let _ = writeln!(o, "skipped {} ({} part, not printed)", p.name, if p.bought { "bought" } else { "reference" });
                continue;
            }
            // A lattice or gyroid core is carried in the mesh (the solid keeps the outside).
            let mesh = ploceus_eval::infill::with_core(p, ploceus_kernel::tessellate_clean(b, &ploceus_kernel::MeshParams::default()), 4_000_000);
            // In its print pose, on the bed (`--as-modelled`: where it is in the assembly).
            let solids = p.topology().map_or(1, |t| t.solids);
            if let Err(e) = gate::single_ok(&p.name, solids, gate::allowed(args)) {
                let _ = writeln!(ew, "{e}");
                refused = true;
                continue;
            }
            match gate::mesh_ok(&p.name, b, &mesh, gate::allowed(args)) {
                Ok(Some(w)) => {
                    let _ = writeln!(ew, "{w}");
                }
                Ok(None) => {}
                Err(e) => {
                    let _ = writeln!(ew, "{e}");
                    refused = true;
                    continue;
                }
            }
            let mesh = if args.iter().any(|a| a == "--as-modelled") { mesh } else { export::alone(model, p, &mesh) };
            let out = dir.join(format!("{}.stl", p.name));
            match std::fs::File::create(&out).and_then(|mut f| ploceus_kernel::stl::write_stl(&mesh, &p.name, &mut f)) {
                Ok(()) => {
                    let pair: Vec<&str> = model.prints.iter().find(|x| x.part == p.name).map_or(vec![], |pp| export::with(model, pp).map(|q| q.name.as_str()).collect());
                    let pair = if pair.is_empty() { String::new() } else { format!("; prints together with {}, where it stands to it: open the files as one object, or use --3mf", pair.join(", ")) };
                    let _ = writeln!(o, "wrote {} ({} triangles{pair})", out.display(), mesh.triangles.len());
                }
                Err(e) => {
                    let _ = writeln!(ew, "cannot write {}: {e}", out.display());
                }
            }
        }
    }
    match export::run(model, args, o, ew) {
        Ok(left_out) => refused |= left_out,
        Err(e) => {
            let _ = writeln!(ew, "{e}");
            return Err(ExitCode::from(2));
        }
    }
    Ok(refused)
}

/// The design without what is worked out of its shapes (checks, loads, welds, tolerances), each
/// place in it where it was.
fn shapes_only(src: &str) -> String {
    use ploceus_lang::ast::Item;
    let (file, was) = ploceus_lang::parser::parse(src);
    let mut b = src.as_bytes().to_vec();
    for i in &file.items {
        let (Item::Check { span, .. } | Item::Require { span, .. } | Item::Loads { span, .. } | Item::Weld { span, .. } | Item::Glue { span, .. } | Item::Precise { span, .. }) = i else { continue };
        b[span.start as usize..span.end as usize].iter_mut().filter(|c| **c != b'\n').for_each(|c| *c = b' ');
    }
    let out = String::from_utf8(b).unwrap_or_else(|_| src.to_string());
    // (A `for` with nothing left in it does not read.)
    if ploceus_lang::parser::parse(&out).1.len() > was.len() { src.to_string() } else { out }
}

/// A part as a file names it is a part as it is told: `side[1]` is `side1`.
pub(crate) fn part_name(s: &str) -> String {
    s.replace(['[', ']'], "")
}

/// No part of that name was drawn: those there are.
pub(crate) fn no_such_part(model: &ploceus_eval::Model, name: &str) -> String {
    match model.parts.iter().find(|p| p.name == name) {
        Some(_) => format!("`{name}` did not build, so there is nothing of it to draw"),
        None => format!("no part `{name}`: there are {}", model.parts.iter().map(|p| format!("`{}`", p.name)).collect::<Vec<_>>().join(", ")),
    }
}

/// One command, its output written to `out` (stdout) and `err` (stderr). The MCP server
/// calls this in its own process, so the rebuild cache carries over from build to build.
pub(crate) fn cli(mut args: Vec<String>, o: &mut String, ew: &mut String) -> ExitCode {
    let status = command(std::mem::take(&mut args), o, ew);
    ploceus_kernel::times::report();
    status
}

/// Whether the design reads and every name in it is known: looked at before anything is built, as it
/// takes milliseconds. If not, says what is wrong.
fn reads(src: &str, dir: Option<&Path>, name: &str, o: &mut String) -> bool {
    use std::fmt::Write;
    let (diags, sources) = ploceus_eval::check_in(src, dir);
    let wrong: Vec<_> = diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).collect();
    for d in &wrong {
        let _ = write!(o, "{}", sources.render(d, src, name));
    }
    if !wrong.is_empty() {
        let _ = writeln!(o, "end: {} error{} in what is written; nothing was built", wrong.len(), if wrong.len() == 1 { "" } else { "s" });
    }
    wrong.is_empty()
}

fn command(mut args: Vec<String>, o: &mut String, ew: &mut String) -> ExitCode {
    use std::fmt::Write;
    split_eq(&mut args);
    if let Some(e) = unknown_flag(&args).or_else(|| stray_arg(&args)) {
        let _ = writeln!(ew, "{e}");
        return ExitCode::from(2);
    }
    // `build --look [out.png]`: build, print the digest and draw the views in one call (the
    // check an agent runs after every change), the same as `render` to look.png.
    let mut look = false;
    if args.first().is_some_and(|c| c == "build")
        && let Some(i) = args.iter().position(|a| a == "--look")
    {
        look = true;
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
    // `--detail <part|part.feature|code|notes|steps|all>` (repeatable, or comma separated) and
    // `--budget <chars>`: how much of the digest to show (see `ploceus_eval::budget`).
    let mut digest_opts = ploceus_eval::DigestOpts::default();
    while let Some(i) = args.iter().position(|a| a == "--detail" || a == "--budget") {
        let flag = args.remove(i);
        let Some(v) = (i < args.len()).then(|| args.remove(i)) else {
            let _ = writeln!(ew, "{flag} needs a value");
            return ExitCode::from(2);
        };
        if flag == "--detail" {
            digest_opts.detail.extend(v.split(',').map(|d| d.trim().to_string()).filter(|d| !d.is_empty()));
        } else {
            match v.parse::<usize>() {
                Ok(n) => digest_opts.budget = n,
                Err(_) => {
                    let _ = writeln!(ew, "--budget takes a number of characters (0: no limit)");
                    return ExitCode::from(2);
                }
            }
        }
    }
    if args.first().is_some_and(|a| a == "docs") {
        return match docs::ask(&args[1..]) {
            Ok(text) => {
                o.push_str(&text);
                ExitCode::SUCCESS
            }
            Err(e) => {
                ew.push_str(&e);
                ExitCode::from(2)
            }
        };
    }
    let (Some(cmd), Some(path)) = (args.first(), args.get(1)) else {
        match args.first() {
            None => ew.push_str(CLI),
            Some(cmd) if usage(cmd).is_some() => ew.push_str(&misused(cmd, &format!("`ploceus {cmd}` needs {}", if matches!(cmd.as_str(), "inspire" | "compare") { "more than that" } else { "a design file" }))),
            Some(cmd) => ew.push_str(&no_command(cmd)),
        }
        return ExitCode::from(2);
    };
    if usage(cmd).is_none() {
        ew.push_str(&no_command(cmd));
        return ExitCode::from(2);
    }
    if cmd == "split" {
        let write = !args.iter().any(|a| a == "--dry-run");
        return match split::run(path, write, o) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                let _ = writeln!(ew, "{e}");
                ExitCode::FAILURE
            }
        };
    }
    if cmd == "edit" {
        return edit_cmd::run(&args[1..], o, ew);
    }
    if cmd == "inspire" || cmd == "compare" {
        let (out, png) = match cmd.as_str() {
            "inspire" if (2..=3).contains(&args.len()) => {
                let (report, png) = design::studies(&design::references(path), true);
                let near = design::closeness(path);
                o.push_str(&near);
                // (Two that have nothing to do with it are only something to read.)
                if near.starts_with(design::NONE) && args.len() == 2 {
                    o.push_str(&design::listed());
                    return ExitCode::SUCCESS;
                }
                o.push_str(&report);
                // (Its source alone, with no picture asked for.)
                if args.len() == 2 {
                    return ExitCode::SUCCESS;
                }
                (&args[2], png)
            }
            "compare" if (4..=5).contains(&args.len()) => {
                let mut models = Vec::new();
                for file in &args[2..] {
                    let Ok(src) = std::fs::read_to_string(file) else {
                        let _ = writeln!(ew, "cannot read {file}");
                        return ExitCode::FAILURE;
                    };
                    let model = ploceus_eval::evaluate_in(&src, Path::new(file).parent());
                    if model.errors() > 0 {
                        o.push_str(&ploceus_eval::digest(&model, &src, file));
                        return ExitCode::FAILURE;
                    }
                    models.push(model);
                }
                (path, design::board(&models))
            }
            _ => {
                let _ = writeln!(ew, "{}", if cmd == "inspire" { "usage: ploceus inspire \"<what it is>\" [out.png]: two example designs, their source and a picture" } else { "usage: ploceus compare <out.png> <a.weave> <b.weave> [c.weave]: the designs side by side in one picture" });
                return ExitCode::from(2);
            }
        };
        if let Err(e) = std::fs::write(out, png) {
            let _ = writeln!(ew, "cannot write {out}: {e}");
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            let _ = writeln!(ew, "cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let src = match explore::overrides(&src, &args) {
        Ok(s)=>s, Err(e)=>{let _=writeln!(ew,"{e}"); return ExitCode::from(2);}
    };
    if cmd == "sweep" || cmd == "optimize" {
        return match explore::run(&src, &args, o) {
            Ok(())=>ExitCode::SUCCESS, Err(e)=>{let _=writeln!(ew,"{e}"); ExitCode::FAILURE}
        };
    }
    let name = Path::new(path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned());
    match cmd.as_str() {
        "test" => {
            // (It is `limit` that holds it to that.)
            if let Some(i) = args.iter().position(|a| a == "--time")
                && let Err(e) = args.get(i + 1).map_or(Err("--time needs how long it may take: `--time 10m`".to_string()), |t| explore::time(t).map(drop))
            {
                let _ = writeln!(ew, "{e}");
                return ExitCode::from(2);
            }
            let dir = Path::new(path.as_str()).parent();
            if !reads(&src, dir, &name, o) {
                return ExitCode::FAILURE;
            }
            // (What a check says of a design with parts missing is of another design.)
            let before = ploceus_eval::asked::with(ploceus_eval::asked::Run::known(), || ploceus_eval::evaluate_in(&src, dir));
            if before.errors() > 0 {
                let _ = write!(o, "{}", ploceus_eval::budget::brief(&ploceus_eval::digest_with(&before, &src, &name, &digest_opts)));
                let _ = writeln!(o, "no check was run: the design has errors, fix those first (`ploceus build {path}`)");
                return ExitCode::FAILURE;
            }
            let words: Vec<String> = (2..args.len()).filter(|&i| !args[i].starts_with("--") && !VALUE_FLAGS.contains(&args[i - 1].as_str())).map(|i| args[i].clone()).collect();
            let open: Vec<&ploceus_eval::CheckReport> = ploceus_eval::asked::waiting(&before).into_iter().filter(|c| words.is_empty() || words.iter().any(|w| ploceus_eval::asked::names(w, &c.text))).collect();
            if ploceus_eval::asked::off() && !open.is_empty() {
                let known = |pass: bool| before.checks.iter().filter(move |c| c.pass == Some(pass));
                let _ = writeln!(o, "checks");
                for c in known(false) {
                    let _ = writeln!(o, "  FAIL  {}  ({})", c.text, c.detail);
                }
                for c in &open {
                    let _ = writeln!(o, "  not solved  {}", c.text);
                }
                let _ = writeln!(o, "end: {} pass, {} FAIL, {} not solved: {}", known(true).count(), known(false).count(), open.len(), ploceus_eval::asked::OFF);
                return if known(false).next().is_none() { ExitCode::SUCCESS } else { ExitCode::FAILURE };
            }
            let mut run = ploceus_eval::asked::Run::named(&words);
            run.kept = !args.iter().any(|a| a == "--again");
            let lot = ploceus_eval::running::lot(before.checks.iter().filter(|c| c.waits() || !run.kept && c.look.is_none()).map(|c| c.text.clone()).filter(|c| words.is_empty() || words.iter().any(|w| ploceus_eval::asked::names(w, c))));
            let model = ploceus_eval::asked::with(run, || ploceus_eval::evaluate_in(&src, dir));
            lot.solved(model.checks.iter().filter(|c| !c.waits()).map(|c| (c.text.as_str(), c.pass, c.detail.as_str())));
            let _ = write!(o, "{}", ploceus_eval::digest::tested(&model, &before, &words, &src, &name));
            let named = |c: &&ploceus_eval::CheckReport| words.is_empty() || words.iter().any(|w| ploceus_eval::asked::names(w, &c.text));
            let missed = words.iter().any(|w| !model.checks.iter().any(|c| ploceus_eval::asked::names(w, &c.text)));
            let checks = model.checks.iter().chain(model.variants.iter().flat_map(|v| &v.checks));
            if !missed && model.variants.iter().all(|v| v.own_errors(&model) == 0) && checks.filter(|c| c.look.is_none()).filter(named).all(|c| c.pass == Some(true) || ploceus_eval::estimates::kept(c)) { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        "check" => {
            let (diags, sources) = ploceus_eval::check_in(&src, Path::new(path.as_str()).parent());
            for d in &diags {
                let _ = write!(o, "{}", sources.render(d, &src, &name));
            }
            if diags.iter().any(|d| d.severity == ploceus_lang::Severity::Error) {
                return ExitCode::FAILURE;
            }
            // Only the reading and names are checked here: nothing is built, so `check` lines
            // are not run. Say so, or `ok` reads as "the design passes".
            let _ = writeln!(o, "ok: it reads and every name resolves (nothing built, `check` lines not run: `ploceus build` measures, `ploceus test` simulates)");
            ExitCode::SUCCESS
        }
        "build" => {
            let dir = std::path::Path::new(path.as_str()).parent();
            if !args.iter().any(|a| a == "--json") && !reads(&src, dir, &name, o) {
                return ExitCode::FAILURE;
            }
            // (`--strict` is the last word on a design: nothing of it is left open.)
            let run = if args.iter().any(|a| a == "--strict") { ploceus_eval::asked::Run::named(&[]) } else { ploceus_eval::asked::Run::known() };
            let mut model = ploceus_eval::asked::with(run, || ploceus_eval::evaluate_in(&src, dir));
            let budget = ploceus_eval::fixes::default_budget();
            ploceus_eval::fixes::verify(&mut model, &src, std::path::Path::new(path.as_str()).parent(), budget);
            if !args.iter().any(|a| a == "--set") {
                history::after_build(path, &src, &mut model);
            }
            if args.iter().any(|a| a == "--json") {
                let _ = write!(o, "{}", ploceus_eval::json_with(&model, &src, &name));
            } else {
                let _ = write!(o, "{}", ploceus_eval::digest_with(&model, &src, &name, &digest_opts));
            }
            // `PLOCEUS_CAPTURE_ATTEMPTS`: a build with an error is kept with its digest.
            validation::attempts::capture(path, &model, o);
            if args.iter().any(|a| a=="--strict") && !explore::valid(&model) {
                return ExitCode::FAILURE;
            }
            let refused = match write_files(&model, &args, o, ew) {
                Ok(r) => r,
                Err(code) => return code,
            };
            if refused {
                return ExitCode::FAILURE;
            }
            if model.errors() > 0 || model.checks.iter().any(|c| c.pass == Some(false)) || model.variants.iter().any(|v| v.failed().next().is_some()) { ExitCode::FAILURE } else { ExitCode::SUCCESS }
        }
        "render" => {
            if args.get(2).is_none_or(|a| a.starts_with("--")) {
                ew.push_str(&misused("render", "`ploceus render` needs the picture to write after the design: `ploceus render design.weave out.png`"));
                return ExitCode::from(2);
            }
            // The GPU device starts while the model builds.
            ploceus_render::warm_up();
            // Build the model ONCE; `--then <out2.png> [flags...]` emits extra renders from the same build.
            let mut jobs: Vec<&[String]> = Vec::new();
            let mut start = 2usize;
            for (i, a) in args.iter().enumerate().skip(2) {
                if a == "--then" {
                    jobs.push(&args[start..i]);
                    start = i + 1;
                }
            }
            jobs.push(&args[start..]);
            let dir = std::path::Path::new(path.as_str()).parent();
            if !reads(&src, dir, &name, o) {
                return ExitCode::FAILURE;
            }
            let mut model = ploceus_eval::asked::with(ploceus_eval::asked::Run::known(), || ploceus_eval::evaluate_in(&src, dir));
            let budget = ploceus_eval::fixes::default_budget();
            ploceus_eval::fixes::verify(&mut model, &src, std::path::Path::new(path.as_str()).parent(), budget);
            if !args.iter().any(|a| a == "--set") {
                history::after_build(path, &src, &mut model);
            }
            // `render` itself says only what is wrong: the digest is `build`'s (and `--detail`'s).
            let digest = ploceus_eval::digest_with(&model, &src, &name, &digest_opts);
            let _ = write!(o, "{}", if look || !digest_opts.detail.is_empty() { digest } else { ploceus_eval::budget::brief(&digest) });
            validation::attempts::capture(path, &model, o);
            // (`build --look … --dxf dir`: the files too.)
            let refused = if look {
                match write_files(&model, &args, o, ew) {
                    Ok(r) => r,
                    Err(code) => return code,
                }
            } else {
                false
            };
            for jargs in jobs {
                let Some(out) = jargs.first().filter(|a| !a.starts_with("--")) else {
                    ew.push_str(&misused("render", "`--then` needs the picture to write: `--then out2.png --view top`"));
                    return ExitCode::from(2);
                };
                let opt = |flag: &str| jargs.iter().position(|a| a == flag).and_then(|i| jargs.get(i + 1)).cloned();
                let max_dim = match opt("--max-dim") {
                    None => None,
                    Some(spec) => match spec.split_once('x').and_then(|(w, h)| Some((w.trim().parse::<usize>().ok()?, h.trim().parse::<usize>().ok()?))) {
                        Some((w, h)) if w >= 28 && h >= 28 => Some((w, h)),
                        _ => {
                            let _ = writeln!(ew, "--max-dim takes WxH (e.g. --max-dim 672x476)");
                            return ExitCode::from(2);
                        }
                    },
                };
                if jargs.iter().any(|a| a == "--review") {
                    let parts: Vec<_> = model.parts.iter().filter_map(|p| Some(view::Part { name: &p.name, body: p.body.as_ref()?, reference: p.outside(), color: view::Part::rgb(p.color.as_deref()), bought: p.bought })).collect();
                    if parts.is_empty() {
                        return ExitCode::FAILURE;
                    }
                    for p in parts.iter().filter(|p| !p.reference) {
                        let _ = writeln!(o, "{}", design::observations(p));
                    }
                    let mut img = view::review(&parts);
                    if let Some((mw, mh)) = max_dim {
                        img = img.downscale_max(mw, mh);
                    }
                    if let Err(e) = std::fs::write(out, img.to_png()) {
                        let _ = writeln!(ew, "{e}");
                        return ExitCode::FAILURE;
                    }
                    let _ = writeln!(o, "wrote {out} (review)");
                    continue;
                }
                let mut style = match opt("--style").as_deref() {
                    None | Some("engineering") => view::Style::Engineering,
                    Some("studio") => view::Style::Studio,
                    Some("silhouette") => view::Style::Silhouette,
                    _ => {
                        let _ = writeln!(ew, "unknown style: use engineering, studio or silhouette");
                        return ExitCode::from(2);
                    }
                };
                if style != view::Style::Engineering && (opt("--section").is_some() || opt("--highlight").is_some()) {
                    let _ = writeln!(ew, "(drawn in engineering style: sections and highlights are)");
                    style = view::Style::Engineering;
                }
                let only = opt("--part").map(|p| part_name(&p));
                // `--pose lid=90,drawer=40`: jointed parts drawn moved to those joint values.
                // Nested joints (`on <parent>`) compose in the parent's posed frame.
                let posed = match opt("--pose") {
                    None => vec![None; model.parts.len()],
                    Some(spec) => match posed_bodies(&model, &spec, o) {
                        Ok(p) => p,
                        Err(e) => {
                            let _ = writeln!(ew, "{e}");
                            return ExitCode::from(2);
                        }
                    },
                };
                let parts: Vec<view::Part> = model
                    .parts
                    .iter()
                    .zip(&posed)
                    .filter(|(p, _)| only.as_ref().map_or(style == view::Style::Engineering || !p.outside(), |o| *o == p.name))
                    .filter_map(|(p, moved)| moved.as_ref().or(p.body.as_ref()).map(|b| view::Part { name: p.name.as_str(), body: b, reference: p.outside(), color: view::Part::rgb(p.color.as_deref()), bought: p.bought }))
                    .collect();
                if parts.is_empty() {
                    let _ = writeln!(ew, "{}", only.as_ref().map_or("nothing to render".to_string(), |p| no_such_part(&model, p)));
                    return ExitCode::FAILURE;
                }
                let section = match opt("--section") {
                    None => None,
                    Some(s) => match view::Section::parse(&s) {
                        Some(s) => Some(s),
                        None => {
                            let _ = writeln!(ew, "--section cuts square to one axis: x=0, y=12.5 or z=20, not `{s}`. For a slanting cut, look along it with `--azimuth 45` at a section through the place");
                            return ExitCode::from(2);
                        }
                    },
                };
                // With no view named: a cut from the side it opens, a spot close up, each in one large
                // picture; else the design from four sides.
                let usual = match (&section, opt("--at")) {
                    (Some(s), _) => vec![[view::View::Right, view::View::Front, view::View::Top][s.axis]],
                    (None, Some(_)) => vec![view::View::Iso],
                    _ => vec![view::View::Iso, view::View::Front, view::View::Right, view::View::Top],
                };
                let views = if let Some(az_s) = opt("--azimuth") {
                    let Ok(az) = az_s.parse::<f64>() else {
                        let _ = writeln!(ew, "--azimuth takes degrees, e.g. --azimuth 135");
                        return ExitCode::from(2);
                    };
                    let el = match opt("--elevation") {
                        Some(es) => match es.parse::<f64>() {
                            Ok(e) => e,
                            Err(_) => {
                                let _ = writeln!(ew, "--elevation takes degrees, e.g. --elevation 30");
                                return ExitCode::from(2);
                            }
                        },
                        None => 28.0,
                    };
                    vec![view::View::Orbit(az.round() as i32, el.round() as i32)]
                } else if let Some(v) = opt("--view") {
                    let mut parsed = Vec::new();
                    for tok in v.split(',').map(str::trim).filter(|s| !s.is_empty()).take(4) {
                        match view::View::parse(tok) {
                            Some(pv) => parsed.push(pv),
                            None => {
                                let _ = writeln!(ew, "--view takes iso, iso-back, front, back, left, right, top, bottom (comma-separated for up to 4; or --azimuth <deg> [--elevation <deg>])");
                                return ExitCode::from(2);
                            }
                        }
                    }
                    if parsed.is_empty() { usual } else { parsed }
                } else {
                    usual
                };
                let highlight: Vec<String> = opt("--highlight").map(|h| h.split(',').map(|s| s.trim().to_string()).collect()).unwrap_or_default();
                let focus = match opt("--at") {
                    None => None,
                    Some(spec) => {
                        let coords: Vec<f64> = spec.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                        if coords.len() != 3 {
                            let _ = writeln!(ew, "--at takes x,y,z (e.g. --at 0,42,40)");
                            return ExitCode::from(2);
                        }
                        Some(ploceus_geom::v3(coords[0], coords[1], coords[2]))
                    }
                };
                let zoom = match opt("--zoom") {
                    None => None,
                    Some(zs) => match zs.trim().parse::<f64>() {
                        Ok(z) if z > 0.0 => Some(z),
                        _ => {
                            let _ = writeln!(ew, "--zoom takes a positive number (e.g. --zoom 4)");
                            return ExitCode::from(2);
                        }
                    },
                };
                let apart = jargs.iter().any(|a| a == "--apart");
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
                if let Some(f) = focus {
                    let z = zoom.unwrap_or(3.0);
                    header += &format!("   ZOOM {}X AT ({}, {}, {})", view::num(z), view::num(f.x), view::num(f.y), view::num(f.z));
                } else if let Some(z) = zoom {
                    header += &format!("   ZOOM {}X", view::num(z));
                }
                if model.errors() > 0 && model.parts.iter().any(|p| p.body.is_none() || p.features.iter().any(|f| f.status != ploceus_eval::Status::Ok)) {
                    header = format!("PARTIAL MODEL ({} ERROR{}: WHAT FAILED IS MISSING)   {header}", model.errors(), if model.errors() == 1 { "" } else { "S" });
                }
                let width = if views.len() == 1 { 95 } else { 102 };
                let mut looks: Vec<String> = Vec::new();
                for g in model.checks.iter().filter_map(|c| c.look.as_deref()) {
                    let mut line = String::new();
                    for w in g.split_whitespace() {
                        if !line.is_empty() && line.len() + 1 + w.len() > width {
                            looks.push(std::mem::take(&mut line));
                            line.push_str("  ");
                        }
                        if !line.trim().is_empty() {
                            line.push(' ');
                        }
                        line.push_str(w);
                    }
                    looks.push(line);
                }
                // (Of the design, not of the picture: once for several drawn by one command.)
                if style != view::Style::Engineering && !o.contains("Form (advisory)") {
                    for part in design::worth_telling(&parts) {
                        let _ = writeln!(o, "{}", design::observations(part));
                    }
                }
                // The screws, nuts and bearings of the `hardware` lines, where they go (a part drawn
                // alone, or the parts laid out side by side, have none).
                let mut fitted: Vec<ploceus_kernel::Body> = Vec::new();
                if only.is_none() && !apart && style != view::Style::Silhouette {
                    let frames = opt("--pose").and_then(|spec| posed_frames(&model, &spec, &mut String::new()).ok());
                    for (part, b) in ploceus_eval::hardware::drawn(&model) {
                        let moved = frames.as_ref().and_then(|f| f[model.parts.iter().position(|p| p.name == part)?]);
                        fitted.push(moved.map_or(b.clone(), |f| b.placed(&f)));
                    }
                }
                if !fitted.is_empty() {
                    header += "   HARDWARE STEEL";
                    if section.is_some() {
                        header += " (CUT: DARK)";
                    }
                }
                let mut parts = parts;
                parts.extend(fitted.iter().map(|b| view::Part { name: "hardware", body: b, reference: false, color: Some(view::STEEL), bought: true }));
                let mut img = view::render(&parts, &views, &view::Options { style, section, highlight, header, looks, apart, focus, zoom });
                if let Some((mw, mh)) = max_dim {
                    img = img.downscale_max(mw, mh);
                }
                if let Err(e) = std::fs::write(out, img.to_png()) {
                    let _ = writeln!(ew, "cannot write {out}: {e}");
                    return ExitCode::from(2);
                }
                let what = if views.len() == 1 { "1 view".to_string() } else { format!("{} views", views.len()) };
                let took = view::last_render().map(|(b, ms)| format!(", drawn on the {} in {ms:.0} ms", b.to_uppercase())).unwrap_or_default();
                let _ = writeln!(o, "wrote {out} ({what}{took})");
            }
            if refused || model.errors() > 0 || model.checks.iter().any(|c| c.pass == Some(false)) || model.variants.iter().any(|v| v.failed().next().is_some()) { ExitCode::FAILURE } else { ExitCode::SUCCESS }
        }
        "drawing" => drawing::run(&args, &src, path, &name, o, ew),
        "probe" => {
            // ploceus probe <file> x,y,z [x,y,z ...]: is each point inside a part's material?
            let model = ploceus_eval::evaluate_in(&shapes_only(&src), std::path::Path::new(path.as_str()).parent());
            if model.errors() > 0 {
                let _ = writeln!(o, "note: the design has errors; probing what was built");
            }
            // Points, and the values of `--set` and `--pose`; anything else is said, not dropped.
            let mut pts: Vec<(String, ploceus_geom::Vec3)> = Vec::new();
            let mut pose: Option<String> = None;
            let mut i = 2;
            while i < args.len() {
                let a = &args[i];
                if a == "--set" || a == "--pose" {
                    if a == "--pose" {
                        pose = args.get(i + 1).cloned();
                    }
                    i += 2;
                    continue;
                }
                let v: Vec<Option<f64>> = a.split(',').map(|x| x.trim().parse().ok()).collect();
                if v.len() != 3 || v.iter().any(Option::is_none) {
                    let hint = if a.contains('=') { " (a joint value goes after --pose: `--pose arm=60`)" } else { "" };
                    let _ = writeln!(ew, "`{a}` is not a point: write x,y,z in mm (e.g. 0,12.5,20){hint}");
                    return ExitCode::from(2);
                }
                pts.push((a.clone(), ploceus_geom::v3(v[0].unwrap(), v[1].unwrap(), v[2].unwrap())));
                i += 1;
            }
            if pts.is_empty() {
                let _ = writeln!(ew, "usage: ploceus probe <file.weave> x,y,z [x,y,z ...] [--pose part=value,...]");
                return ExitCode::from(2);
            }
            let posed = match &pose {
                None => vec![None; model.parts.len()],
                Some(spec) => match posed_bodies(&model, spec, o) {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = writeln!(ew, "{e}");
                        return ExitCode::from(2);
                    }
                },
            };
            let meshes: Vec<(&str, ploceus_kernel::Mesh)> = model
                .parts
                .iter()
                .zip(&posed)
                .filter_map(|(p, moved)| moved.as_ref().or(p.body.as_ref()).map(|b| (p.name.as_str(), ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.002, max_angle: 0.05 }))))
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
                let _ = writeln!(o, "{text}: {what}");
            }
            ExitCode::SUCCESS
        }
        _ => {
            ew.push_str(&no_command(cmd));
            ExitCode::from(2)
        }
    }
}

/// The commands and their options: the one place they are written.
const CLI: &str = "\
CLI COMMANDS
  ploceus build <file.weave> [--look [out.png] [render options]] [--set name=value,...] [--strict] [--json]
               [--stl <dir>] [--step <out.step>] [--3mf <out.3mf>] [--dxf <dir>] [--bom <out.csv>] [--as-modelled] [--with-reference]
               exports are validated: a part with a broken mesh or solid is left out (--allow-invalid writes it anyway;
               --allow-partial: a design with errors); --strict fails on any warning, and solves every check
               [--detail part|part.feature|code|notes|steps|all] [--budget chars]  (a long digest is summarised; ask for detail)
  ploceus check <file.weave>   reads it and looks up every name, in a moment; builds nothing
  ploceus test <file.weave> [checks or parts ...] [--time 10m] [--set name=value] [--again]
               solves the checks that need a simulation: all without an answer yet, or only those named
               (`safety_factor`, `arm`, or a check's start); --again solves those that have one too;
               --time stops it there, with the answers it has (they are kept: the next call goes on)
  ploceus render <file.weave> <out.png> [--style engineering|studio|silhouette] [--set name=value]
               [--view iso|iso-back|front|back|left|right|top|bottom]  (comma-separated for up to 4; none: iso, front, right, top)
               [--azimuth <deg>] [--elevation <deg>] [--section x=0]  (one large view of the cut, unless --view says)
               [--at x,y,z] [--zoom <factor>]  (one large view close up) [--part name] [--apart] [--pose p=val,...]
               [--highlight f1,f2] [--review] [--max-dim WxH] [--then <out2.png> ...]  (reuses the same build for extra renders)
  ploceus sweep <file.weave> [--time 5m]   every param at both ends of its range: what breaks there; solves nothing
  ploceus sweep <file.weave> --param name[=start:end:step],... [--require \"<check>\"] [--time 5m]
               each size: whether it builds, and what every check measures; only a check required is solved
  ploceus optimize <file.weave> --vary name,... --minimize volume|mass [--require checks] [--require \"<check>\" ...]
               [--time 5m] [--allow-warnings]   any check constrains it, simulations included: screened on the
               reduced models, confirmed with the full tiered simulations; reports the values and the ACTIVE constraints
  ploceus probe <file.weave> x,y,z [...] [--pose p=val,...]  (each point inside a part, or empty; posed: closed loops solved)
  ploceus edit <file.weave> replace|insert-after|insert-before|append|delete|rename|set <target> [text] [--then ...] [--dry-run]
  ploceus hardware [words] [--all] [--weave]   bought parts, found by words; one of them: sizes, its hole, how to write it
  ploceus docs [topic] [words]   a topic, or only its lines with those words: `ploceus docs materials tpu`; `ploceus docs topics` lists them
  ploceus drawing <file.weave> <out.svg> [--part name] [--sheet A4|A3] [--png]
  ploceus import <file> ... [-o <folder>] [--scale 25.4] [--h 3]   CAD files (STEP, IGES, BREP, FCStd, STL, 3MF, OBJ, DXF …) as
               a design, a part for each solid (a folder or a design: the files it has); says what they leave out (-o writes it; --scale: a mesh's unit; --h: an outline's depth)
  ploceus split <design.weave> [--dry-run]   one file per part in parts/, shared sizes in params.weave; parts unchanged
  ploceus inspire \"<what it is>\" [out.png]   two examples in one picture, and their source
  ploceus compare <out.png> <a.weave> <b.weave> [c.weave]   the designs side by side in one picture
  ploceus warm [status|stop]   the background helper that makes the next build quick (PLOCEUS_WARM=off: none is kept)
  ploceus mcp   the agent's tools on stdio
";
/// The commands for working on Ploceus itself.
const DEV: &str = "\
DEVELOPER COMMANDS (not the design loop; corpus/README.md, docs/agent-dev.md)
  ploceus corpus [--sample] [--record] [--baseline] [--update] [--jobs n]   build the corpus, valid/refused/failed/timeout
  ploceus sweep-all [--sample] [--record] [--baseline]   every ranged param of every corpus design, refusals with code + fix
  ploceus physical predict [--write] | check | compare <results.tsv>   test-coupon predictions against printed results
  ploceus seqfuzz [--seed S] [--n 200] [--reduce 5] [--record] [--baseline]   generated programs of 3-20 features,
               with parameter edits at face splits/merges, reversed selection lists and warm caches compared
  ploceus limits [--only text] [--sample] [--jobs n]   per corpus design, the fillet radius / chamfer size / shell
               thickness where it starts refusing, and whether that limit is geometric or a kernel limit
  Debugging the kernel and evaluator (docs/agent-dev.md):
  ploceus explain <file.weave> [--feature part.feature] [--out dir] [--radius mm] [--no-render] [--time 120s]
               a refused feature: kernel call, operands, nearby faces/edges, B-rep dumps, pictures, a kernel test
  ploceus reduce <file.weave> --keep CODE|panic|invalid|timeout|<regex> [-o out.weave] [--time 60s] [--jobs n]
               the smallest design that still shows the problem
  ploceus corpus --codes [--only <text|CODE>]   which designs give which codes (--only E0520: designs expecting it)
  ploceus cluster [records|results|manifest|attempts-dir ...] [--top n]   refusals and failures from fuzz, corpus,
               sweep and captured agent attempts grouped by signature (op, stage, surfaces, class), one repro each
  ploceus dashboard [--corpus f] [--sweep f] [--eval results.json] [--attempts dir]   first-attempt success, successes by
               feature, correct refusals, unsupported geometry, internal failures, partial results, verified fixes;
               exit 1 when a previously supported design or sweep point now refuses
";

fn docs_text(topic: &str) -> &'static str {
    const SYNTAX: &str = "\
SYNTAX
  design my_part \"Short description\"
  param wall = 2.4 in 1.6..5 @user \"Optional note\"
  let outer = size(pcb_l + 2*wall, pcb_w + 2*wall)

  // Part modifiers: reference | fixed | material <al6061|steel|abs|oak|PETG|...> | made: <machined|sheet|cut|moulded|cast|printed>
  //   (both: `ploceus docs materials`) | print: <side|flipped> | infill: 40 | walls: 3 | dropped
  //   | color \"galaxy black\" (a filament colour: `ploceus docs colours`) or \"#rrggbb\" (how it is drawn in renders, the app and exports)
  part desk reference fixed {
    slab = box(100, 60, h: 25) at {x: 0, y: 0, z: 0}
  }
  part body material PETG color \"#e8823a\" {
    base   = rounded_box(outer, h: 20, r: 4)
    cavity = cut pocket(inset: wall, depth: 18, r: 2) on base.top
    holes  = cut hole(M3 clearance) on base.top at corners(40, 30) through
    side_h = cut hole(d: 4) on base.side(-y) at {z: 10} through wall
    deep_h = cut cylinder(d: 4) on base.side(+x) at {z: 10} through 12
    fil    = fillet base.top.edges 1.5
    ch     = chamfer edges(base.top, cavity) 0.6
  }

  // Shapes: box(x:,y:,z:), rounded_box, plate, rounded_plate, cylinder, tube, sphere, cone(d1,d2,h:),
  //         hex(M3 nut|af:), slot, pocket(inset:,depth:,r:) (requires inset:; else cut rounded_box),
  //         hole(M3 clearance|tap|d:,flat:), port(w,h) (30 mm straight clear room + 3 mm radius + 4 mm cable exit),
  //         gear, snap_hook(w:,overlap:,release:) on <face> toward +y [mirror y] (opts: t:,l:,lead:; flex room behind),
  //         text(\"HI\",size:,h:)
  // Freeform (`ploceus docs freeform`): polygon(..., spline(...)), revolve, sweep(..., along: path(...)),
  //   loft(a, b, h:), draft, thread, bend/twist/bulge/pinch, wrapped text, knurl/dimples/bumps, blends
  // Long tails, one topic each: `ploceus docs sims` (loads, supports, load cases, heat, water, motion),
  //   `assembly` (joints, mates, steps, glue), `printing` (printer, print sides, fits), `params` (units, variants), `tolerances` (`tolerance arm.bore H7`, datums, finish),
  //   `freeform`, `features`, `mechanisms`, `edit` (changing lines by name), `codes`; `ploceus docs topics`
  // Rules:
  //   First feature in a part makes the body (no verb); later features MUST start with add|cut|intersect (bend/twist/bulge/pinch excepted).
  //   Keep all feature lines in a part at the same indent (extra indent = line continuation, E0106).
  //   `on <face> at {x, y}` uses world coordinates on that face plane.
  //   `through` cuts all the way; `through wall` measures the local wall; `through <expr>` cuts exact length.
  //   W0577 (locked together) means a non-print-in-place part cannot physically be inserted/assembled.
";
    const STD: &str = "\
STANDARD LIBRARY (std.*)
  Invoke inside a part block:
    part motor bought { m = std.nema17() at {x: 0, y: 0, z: 0} along -z }

  Bought parts, 7,000 sizes from their makers' sheets: screws, inserts, pins, bearings, magnets,
  rails, profiles, springs, motors, servos, fans, batteries, switches, displays, boards, connectors.
    ploceus hardware                     // what there is, by group
    ploceus hardware rail block          // search
    ploceus hardware 608 bearing         // one: sizes, source, its hole, how to write it
  The same words in a design:
    seat = cut hole(608 bearing) on plate.top     // the size and depth it needs; also hex(M5 nut), cutout(IEC inlet)
    hardware 608 bearing x1 at body.seat          // to buy, checked against its hole
    part motor bought { m = std.dc_motor(\"RS-540RH/SH\") }     // the thing itself: std.<entry>(\"size\")
  Boards and devices:
    std.raspberry_pi_4b(pcb_t) / std.raspberry_pi_5(pcb_t) / std.raspberry_pi_zero_2_w(pcb_t)
    std.raspberry_pi_pico() / std.arduino_uno_r3(pcb_t) / std.arduino_nano() / std.pcb(w, d, t: 1.6)
    std.phone(w, h, t) / std.tablet(w, h, t) / std.earbuds_case(w, d, h)      // `usb` is a port
    std.usb_c_receptacle() / std.micro_usb_receptacle() / std.barrel_jack()   // `socket` is a port
  One the catalogue does not have: `catalog name \"Title\" @\"source\" { sizes: [d, h]  \"small\": [12, 6]  … }` (skill ploceus-parts)

  Reference features directly across parts:
    m3_h = cut hole(M3 clearance) on plate.top at motor.holes through
";
    const ASSEMBLY: &str = "\
ASSEMBLY & HARDWARE
  motion {
    lid    slide +z range [0, 40] \"Lid removal\"
    door   hinge +x at {y: 32, z: 40} range [0, 110] \"Door swing\"
    fan    with lid                                          // moves rigidly with lid
    pinion hinge +z at {x: 0, y: 0, z: 11} continuous        // round and round; one such line per real input
    wheel  gear pinion                                       // driven: ratio and axis from the teeth
    hand   gear wheel.small                                  // a compound gear: which of its gears
    bar    gear pinion range [-10, 40]                       // a `rack` slides; its stops limit the pinion
    dial   hinge +z at {x: 40.5, y: 0, z: 11} follows pinion ratio -0.5
    big    belt drive                                        // pulleys: ratio of radii
    lifter cam shaft                                         // follower lifted by the cam outline
    nut    screw +z at {x: 0, y: 0, z: 0} lead 1.5           // turns and advances
    arm    ball at {x: 0, y: 0, z: 20} range [0, 40]         // tilts every way
    pcb    on box.posts.top                                  // placed: rests on those faces
    align  pcb.mount to box.pilots                           // placed: holes on those axes
    mate   lid.plate to box.rim                              // placed: faces touch
  }

  // How a person puts it together, where the order worked out from the shapes is not that:
  assembly {
    frame                                                    // a line is a step; the first is what the rest is built on
    make wings \"Wings\" { slide, wing_front, wing_back }      // built by itself first, then used like a part
    wings \"Until the slide drops over the rod.\"
    back
    check \"Turn the crank: the wings flap.\"                  // to try, after the step above
  }
  glue horn to frame with superglue                          // also epoxy, wood glue, thermal tape, \"Titebond III\" @\"page\"; 15 MPa last

  hardware M3x12 countersunk x4 at lid.screws \"Lid bolts\"
  hardware M4x25 socket x1 at arm.pivot nut: arm.trap   // bolt into a nut trap: says if it reaches through the nut (W0685)

  // Loads and supports for the simulations: `ploceus docs sims`; printer and print sides: `ploceus docs printing`;
  // units and variants: `ploceus docs params`
";
    const CHECKS: &str = "\
CHECKS & REQUIREMENTS
  check single_solid(box, lid)
  check stress(bracket) <= bracket.material.yield / 2   // needs `load`/`fixed` lines; the rest: `ploceus docs sims`
  check min_wall(box, lid) >= 1.6                 // each part measured; the thinnest named
  check fits_bed(box, lid, bed: size(220, 220, 250))
  check gap(motor.shaft, bracket) >= 1.0          // supports part.feature selectors
  check width(box.cavity) >= 40                   // also depth(), height(), top(), bottom(), volume()
  check tip_angle(stand, with: phone) >= 10 deg   // how far it leans before it falls, with what it holds; says what push at its top tips it, and which way
  check visible(phone.body.side(-y)) >= 90
  check plugs_in(phone.usb)
  check seated(lid, box)                          // they touch where one rests on the other
  check clearance(lid, box) >= 0.2                // the play beside that
  check water_held(dish) <= 1 ml                  // left standing after a rinse, set on a flat counter
                                                  // (whether a thing floats, and upright, is not checked: work it out)
  check moves(hook, load: 2 kg at hook.tip) <= 1 mm
  check lands(die, in: tray, against: [tower, tray])
  check mass(box) <= 80 g                         // in its material
  check printable(box)                            // prints without support (`ploceus docs printing`)
  check makeable(arm)                             // can be made the way it says (`ploceus docs materials`)
  check material(PETG).softening - 10 K >= 60 degC
  check assembles(pcb, box)                       // a way in: slides, drops, turns
  check assembly_order()                          // parts and screws in order, driver access
  check stackup(pcb, lid) >= 1.5                  // gap less tolerances (stackup_rss: statistical)
  require wall >= 1.6 @user
  accept W0752 platform.track \"slot was asked for\"   // keep a warning that cannot clear without breaking a requirement: an accepted note, not counted
";
    const FEATURES: &str = "\
EVERYDAY FEATURES
  Directions: `along` takes +x, a vector [1, 1, 0] or {x: 1, z: 1}, or a flat face (out of it):
    peg  = add cylinder(d: 4, h: 6) at {x: 20, y: 0, z: 5} along body.side(+x)
    stay = add cylinder(d: 3, h: 30) at {x: -10, y: 0, z: 3} along [1, 0, 1]
  Radial copies: `along outward` (or inward) points each copy away from the middle of them all;
  `spin outward` turns copies on a face so their length runs radially:
    spokes = add cylinder(d: 4, h: 12) at circle(6, d: 16, centre: {z: 5}) along outward
    slots  = cut slot(10, 3, depth: 1) on disc.top at circle(4, d: 12) spin outward
  Named outline points: a point's name names the side from it and the round at it, so inserting
  points later does not move them (numbers still work). Sketch points are named already:
    body = polygon([0, 0], toe: [40, 0], [40, 8], [5, 8], [5, 30], top: [0, 30], h: 20)
    h1   = cut hole(d: 3, depth: 4) on body.side(toe)
  Offsets from a face (face + length, out of the face; - goes in), for rows and `up_to`:
    holes  = cut hole(d: 2, depth: 5) on body.top at row(3, 10, from: body.side(-x) - 5)   // x -15, -5, 5
    vents  = cut hole(d: 2) on wall.side(-y) at row(3, 6, from: post.top + 3.5) through wall
    pillar = add cylinder(d: 4) on base.top up_to lid_seat.top - 0.5
  One size law for several rounds: fixed ends, so features agree where they meet:
    let taper = law(1, 3, along: x)                 // over the part's first shape; or from: -40, to: 40
    a = fillet edges(body.top, body.side(-y)) taper
    b = fillet edges(step.floor, body.side(-y)) taper
  Ribs and gussets by intent: in the inside corner of two faces (the one it stands on first),
  sized to the corner unless given (`size: 10` or [along, up], `t:`), `n:` or `at` along it,
  `root:` rounds its foot. Its faces: slope, side(..) (the flat sides), foot, heel:
    ribs = add rib() between base.top and wall.side(-y)
    gus  = add gusset(size: 12, t: 3, root: 1, n: 2) between base.top and wall.side(-y)
  Between two walls facing each other it is a web across the gap, as tall as they share
  (`size:` its height from the bottom):
    web1 = add web(t: 2) between cavity.side(-x) and cavity.side(+x)
  Bosses: `boss(d: 8, h: 10, root: 1.5)` on a face, rounded into it (`draft 2` leans its side).
  `root: auto` (boss, rib, web) picks the usual root; `draft auto` the usual 1 degree.
  Holes printed sideways: `hole(d: 5, print: teardrop)` (or diamond) puts a 45-degree point on the
  side that is up as the part prints (+z, or away from its `print:` side); `print: auto` does it
  only for holes lying within 45 degrees of level, and leaves upright ones round. Plain holes only.
  Codes: E0650 print, E0651-E0653 ribs, E0654 directions, E0655 laws, E0656 rows, W0650, W0651.
";
    const ALL: &str = "";
    let _ = ALL;
    match topic {
        "syntax" => SYNTAX,
        "std" => STD,
        "assembly" | "hardware" => ASSEMBLY,
        "checks" | "check" => CHECKS,
        "cli" => CLI,
        "dev" => DEV,
        "features" | "ribs" | "holes" => FEATURES,
        "mechanisms" | "gears" | "springs" | "infill" => include_str!("../../../agent-eval/kit/skills/ploceus-mechanisms/SKILL.md"),
        "printing" | "print" | "fits" => ploceus_eval::printing::DOC,
        _ => concat!(
            "PLOCEUS QUICK REFERENCE (`ploceus docs syntax|std|assembly|checks|sims|materials|tolerances|printing|params|freeform|features|mechanisms|edit|cli|codes|colours`; `ploceus docs topics` lists them)\n\n",
            "SYNTAX\n  design name \"desc\"\n  param p = 2.4 in 1.6..5 @user\n  let x = 2 * p\n  part p [bought|reference] [fixed] [material PETG] [color \"galaxy black\"|\"#e8823a\"] [print: flipped] [dropped] { feat = [add|cut] shape(...) [on face] [at pt|row|grid|circle|corners|around] [through [wall|<len>]] }\n  shapes: box, rounded_box, plate, rounded_plate, cylinder, tube, sphere, cone, hex, slot, pocket, hole, port, gear, polygon(..., spline(...)), revolve, loft, sweep(prof, along: path(..., r:)), fillet, chamfer, shell\n  note: `on <face> at {x, y}` uses world coordinates on that face plane.\n\n",
            "STD LIBRARY\n  `ploceus hardware [words]` searches 7,000 sizes of bought parts and prints how to write each: cut hole(608 bearing), hex(M5 nut), cutout(IEC inlet); hardware 608 bearing x1 at body.seat; m = std.nema17(length: 40), std.raspberry_pi_4b(pcb_t: 1.4), std.phone(w: 75, h: 160, t: 9)\n\n",
            "BOUGHT OR REFERENCE\n  still there when the finished thing is carried away (a wheel, a motor, a shock): part motor bought \"Gearmotor, 37 mm\" @\"page\" specs {voltage: 12 V} { … }: solid, weighed, bought, a step in the assembly\n  not (the table it clamps to, the phone it holds): part table reference { … }: a ghost, none of these\n\nASSEMBLY & HARDWARE\n  motion {\n    lid slide +z range [0, 40]\n    pinion hinge +z at {x: 0, y: 0, z: 11} continuous   // round and round; stops: range [0, 90]\n    cradle hinge +x at {x: 0, y: 0, z: 36} range [-45, 45] on pinion\n    wheel gear pinion   // driven (also belt, cam, follows pinion ratio -0.5)\n    rod hinge +z at {x: 52, y: 0} on wheel\n    slider slide +x range [-12, 12]\n    rod hinge +z at {x: 90, y: 0} on slider   // a second line closes a linkage; the wheel drives it\n    fan with lid\n  }\n  hardware M3x12 countersunk x4 at lid.screws   // or list: at [a.h1, b.h2]; into a nut trap: nut: base.trap\n\n",
            "CHECKS\n  single_solid, min_wall, fits_bed, gap(a[.feat], b[.feat]), width/depth/height/top/bottom/volume, tip_angle, visible, plugs_in, moves, lands\n\n",
            "CLI\n  build [--look] [--stl] [--step] [--3mf] [--json] | check | render [--style engineering|studio|silhouette] [--view iso|iso-back|front|back|left|right|top|bottom] [--azimuth deg] [--elevation deg] [--section x=0] [--apart] [--pose p=val] | drawing [--sheet A4|A3] [--png] | sweep | optimize | probe | docs\n"
        ),
    }
}
