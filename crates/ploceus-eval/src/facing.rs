//! Every problem about a face says which way that face points.
//!
//! A feature's `top` is its far end from the face it grew out of, so `arm.top` of an arm grown
//! out of `body.side(+y)` faces +y, not up. A message naming `arm.top` without saying so is
//! read as "the upper face". After a build, each problem whose message names a flat face
//! (`part.feature.face`, or `feature.face` of the part it is about) gets the way it faces
//! appended, unless the face's own name already says it (`side(+x)` facing +x).

use crate::{Ev, PartModel};
use ploceus_lang::ast::File;

/// Problems about where a feature went on the face it was placed on: they say which way that
/// face points, since the feature's directions follow it.
const PLACED: &[&str] = &["W0510", "W0511", "W0536", "W0513", "W0514", "W0516", "E0538", "E0539", "E0540"];

/// Add "(`arm.top` faces +y)" to problems that name faces, and to suggested faces in fix lines.
pub(crate) fn annotate(ev: &mut Ev, file: &File) {
    let mut diags = std::mem::take(&mut ev.diags);
    for d in &mut diags {
        let part_of_path = d.path.as_deref().map(|p| p.split('.').next().unwrap_or(p).to_string());
        // Messages that say it already.
        let said = d.message.contains(" faces ") || d.message.contains("(facing");
        let mut notes: Vec<String> = Vec::new();
        for r in quoted(&d.message).into_iter().filter(|_| !said) {
            if notes.len() >= 3 {
                break;
            }
            if let Some(w) = way(ev, &r, part_of_path.as_deref())
                && !notes.iter().any(|n| n.starts_with(&format!("`{r}`")))
            {
                notes.push(format!("`{r}` faces {w}"));
            }
        }
        // Placed on a face the problem does not name: the face it was placed on.
        if notes.is_empty()
            && !said
            && PLACED.contains(&d.code)
            && let Some(path) = d.path.as_deref()
            && let Some((part, feat)) = path.split_once('.')
            && let Some(face) = placed_on(file, part, feat)
            && let Some(w) = way(ev, &face, Some(part))
        {
            notes.push(format!("placed on `{face}`, which faces {w}"));
        }
        if !notes.is_empty() {
            d.message = format!("{} ({})", d.message, notes.join(", "));
        }
        // `did you mean `arm.top`?`: which way the face it offers points, said after the fix
        // so the fix itself reads (and is copied) as written.
        if let Some(fix) = d.fix.clone()
            && !fix.contains(" faces ")
        {
            let mut ways: Vec<String> = Vec::new();
            for r in quoted(&fix).into_iter().take(3) {
                if let Some(w) = way(ev, &r, part_of_path.as_deref())
                    && !ways.iter().any(|n| n.starts_with(&format!("`{r}`")))
                {
                    ways.push(format!("`{r}` faces {w}"));
                }
            }
            if !ways.is_empty() {
                d.fix = Some(format!("{fix} ({})", ways.join(", ")));
            }
        }
    }
    ev.diags = diags;
}

/// The face a feature's line places it `on`, as written (`arm.top`).
fn placed_on(file: &File, part: &str, feat: &str) -> Option<String> {
    use ploceus_lang::ast::{FeatureOp, Item};
    file.items.iter().find_map(|i| match i {
        Item::Part(p) if p.name.name == part => p.features.iter().find(|f| f.name.name == feat).and_then(|f| {
            let clauses = match &f.op {
                FeatureOp::Shape { clauses, .. } | FeatureOp::Dress { clauses, .. } => clauses,
            };
            clauses.iter().find(|c| c.kw.name == "on").and_then(|c| c.value.as_ref()).map(crate::expr::render)
        }),
        _ => None,
    })
}

/// The text between backticks in a message.
fn quoted(m: &str) -> Vec<String> {
    m.split('`').skip(1).step_by(2).map(str::to_string).collect()
}

/// Which way a named face points, if `r` names one flat face (or a set facing one way) and
/// its name does not say it already.
fn way(ev: &Ev, r: &str, part: Option<&str>) -> Option<String> {
    if r.contains(' ') || !r.contains('.') {
        return None;
    }
    let bits: Vec<&str> = split_dots(r);
    let (pm, feat, role): (&PartModel, &str, &str) = match bits.as_slice() {
        [p, f, role] => (ev.parts.iter().find(|x| x.name == *p)?, f, role),
        [f, role] => {
            // `a.b`: a part's feature (not a face), or a face of the part the problem is about.
            if ev.parts.iter().any(|x| x.name == *f) {
                return None;
            }
            (ev.parts.iter().find(|x| Some(x.name.as_str()) == part)?, f, role)
        }
        _ => return None,
    };
    let (base, copy) = crate::value::split_copy(feat);
    let fi = pm.feats.iter().find(|x| x.name == base)?;
    let mut dirs: Vec<String> = Vec::new();
    for inst in fi.copies(copy) {
        for (rr, fp) in &inst.faces {
            if rr == role
                && let Some(fp) = fp
            {
                let d = crate::part::lean_name(fp.frame.z);
                if !dirs.contains(&d) {
                    dirs.push(d);
                }
            }
        }
    }
    if dirs.is_empty() || dirs.len() > 3 {
        return None;
    }
    // `side(+x)` facing +x says it already.
    if dirs.len() == 1 && role.contains(&format!("({})", dirs[0])) {
        return None;
    }
    Some(dirs.join(", "))
}

/// `a.b.side(+x)` into its names, keeping a parenthesised role whole.
fn split_dots(r: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, c) in r.char_indices() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            '.' if depth == 0 => {
                out.push(&r[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&r[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(split_dots("box.body.side(+x)"), vec!["box", "body", "side(+x)"]);
        assert_eq!(split_dots("posts[2].top"), vec!["posts[2]", "top"]);
        assert_eq!(quoted("`a.top` and `b` here"), vec!["a.top", "b"]);
    }
}
