//! `ploceus edit <file> <op> <target> [text] [--then <op> <target> [text]]... [--dry-run]`: change
//! a design by name (see [`crate::edit`]), write it, and build it: what changed, then the digest.

use crate::edit::{self, Op};
use std::path::Path;
use std::process::ExitCode;

/// Ops that take no text.
fn takes_text(op: &str) -> bool {
    !matches!(op.trim().to_ascii_lowercase().as_str(), "delete" | "remove")
}

/// The edits written on a command line: `<op> <target> [text]`, joined by `--then`.
pub fn parse_ops(args: &[String]) -> Result<Vec<Op>, String> {
    let mut ops = Vec::new();
    for group in args.split(|a| a == "--then") {
        let g: Vec<&str> = group.iter().map(String::as_str).filter(|a| *a != "--dry-run").collect();
        match g.as_slice() {
            [] => return Err("an edit is `<op> <target> [text]`".into()),
            [op] => return Err(format!("`{op}` needs a target, e.g. `ploceus edit design.weave {op} box.cavity …`")),
            [op, target] => ops.push(Op::new(op, target, None)?),
            [op, target, text @ ..] => {
                if !takes_text(op) {
                    return Err(format!("`{op} {target}` takes no text; got `{}`", text.join(" ")));
                }
                ops.push(Op::new(op, target, Some(&text.join(" ")))?);
            }
        }
    }
    Ok(ops)
}

/// Apply edits to a file and write it (unless `dry_run`): what changed, one line each. A
/// refusal leaves the file as it was.
pub fn edit_file(file: &str, ops: &[Op], dry_run: bool) -> Result<String, String> {
    let src = std::fs::read_to_string(file).map_err(|e| format!("cannot read {file}: {e}"))?;
    let applied = edit::apply(&src, ops, Path::new(file).parent())?;
    if !dry_run {
        std::fs::write(file, &applied.src).map_err(|e| format!("cannot write {file}: {e}"))?;
    }
    let mut o = String::new();
    for s in &applied.said {
        o += &format!("edit: {s}\n");
    }
    if dry_run {
        o += &format!("(dry run: {file} not written)\n");
        o += &diff(&src, &applied.src);
    }
    Ok(o)
}

/// The changed lines, old then new, for a dry run.
fn diff(a: &str, b: &str) -> String {
    let (al, bl): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
    let pre = al.iter().zip(&bl).take_while(|(x, y)| x == y).count();
    let post = al[pre..].iter().rev().zip(bl[pre..].iter().rev()).take_while(|(x, y)| x == y).count();
    let mut o = String::new();
    for (i, l) in al[pre..al.len() - post].iter().enumerate() {
        o += &format!("-{:>4} {l}\n", pre + i + 1);
    }
    for (i, l) in bl[pre..bl.len() - post].iter().enumerate() {
        o += &format!("+{:>4} {l}\n", pre + i + 1);
    }
    o
}

pub fn run(args: &[String], o: &mut String, ew: &mut String) -> ExitCode {
    let Some(file) = args.first() else {
        ew.push_str("usage: ploceus edit <file.weave> <op> <target> [text] [--then <op> <target> [text]]... [--dry-run]\n");
        return ExitCode::from(2);
    };
    let dry = args.iter().any(|a| a == "--dry-run");
    let ops = match parse_ops(&args[1..]) {
        Ok(ops) => ops,
        Err(e) => {
            ew.push_str(&format!("{e}\n"));
            return ExitCode::from(2);
        }
    };
    match edit_file(file, &ops, dry) {
        Ok(said) => {
            o.push_str(&said);
            if dry {
                return ExitCode::SUCCESS;
            }
            crate::warm::cli(vec!["build".into(), file.clone()], o, ew)
        }
        Err(e) => {
            ew.push_str(&format!("not edited: {e}\n"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_line_edits() {
        let a: Vec<String> = ["set", "wall", "2.4", "--then", "delete", "box.round", "--then", "replace", "box.holes", "cut", "hole(d:", "3)", "through"].iter().map(|s| s.to_string()).collect();
        let ops = parse_ops(&a).unwrap();
        assert_eq!(ops.len(), 3);
        assert_eq!(ops[2], Op::Replace { target: "box.holes".into(), text: "cut hole(d: 3) through".into() });
        assert!(parse_ops(&["delete".to_string(), "a".into(), "b".into()]).is_err());
    }

    #[test]
    fn writes_the_file_and_builds() {
        let dir = std::env::temp_dir().join(format!("ploceus-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("d.weave");
        let src = "param w = 20\n\npart p material PLA {\n  body = box(w, 10, h: 5)   // base\n  hole = cut hole(d: 3) on body.top through\n}\n";
        std::fs::write(&f, src).unwrap();
        let fs = f.to_string_lossy().into_owned();
        let (mut o, mut e) = (String::new(), String::new());
        let args: Vec<String> = [fs.as_str(), "set", "w", "30"].iter().map(|s| s.to_string()).collect();
        let code = run(&args, &mut o, &mut e);
        assert_eq!(code, ExitCode::SUCCESS, "{o}{e}");
        assert!(o.starts_with("edit: set `w` from `20` to `30` (line 1)\n"), "{o}");
        assert!(o.contains("built in "), "the digest follows: {o}");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), src.replace("w = 20", "w = 30"));
        // A refusal leaves the file alone.
        let (mut o, mut e) = (String::new(), String::new());
        let args: Vec<String> = [fs.as_str(), "delete", "p.body"].iter().map(|s| s.to_string()).collect();
        assert_eq!(run(&args, &mut o, &mut e), ExitCode::FAILURE);
        assert!(e.contains("still used by `p.hole`"), "{e}");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), src.replace("w = 20", "w = 30"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
