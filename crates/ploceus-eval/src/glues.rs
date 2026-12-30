//! Parts glued to each other: `glue shelf to wall 15 MPa`. They are one where they touch, and the glue is
//! held against what it takes there, pulled and sheared, over a patch of it: how a corner of it peels, how
//! it ages and how thick it lies are not in that.

use crate::value::{PartRef, Value};
use crate::{Ev, Model};
use ploceus_lang::ast::{Expr, File, Item};
use ploceus_lang::units::{Dim, trim};
use ploceus_lang::{Diag, Span};

/// What the figure leaves out, to be said with it.
pub(crate) const LEAVES: &str = "how a corner of it peels, how it ages and how thick it lies are not in this";

#[derive(Clone, Debug)]
pub struct Glue {
    /// The parts, by index in the design, and by name.
    pub parts: (usize, usize),
    pub names: (String, String),
    /// What it takes, MPa, where the design says.
    pub takes: Option<f64>,
    pub span: Span,
}

pub(crate) fn joined<'a>(glues: &'a [Glue], a: &str, b: &str) -> Option<&'a Glue> {
    glues.iter().find(|g| (g.names.0 == a && g.names.1 == b) || (g.names.0 == b && g.names.1 == a))
}

pub(crate) fn read(ev: &Ev, file: &File) -> (Vec<Glue>, Vec<Diag>) {
    let (mut out, mut diags): (Vec<Glue>, Vec<Diag>) = Default::default();
    for it in &file.items {
        let Item::Glue { a, b, takes, span } = it else { continue };
        match line(ev, a, b, takes.as_ref(), *span) {
            Ok(g) if joined(&out, &g.names.0, &g.names.1).is_some() => diags.push(Diag::error("E0647", format!("`{}` is glued to `{}` twice", g.names.0, g.names.1), *span).fix("keep one of the lines")),
            Ok(g) => out.push(g),
            Err(d) => diags.extend(d),
        }
    }
    (out, diags)
}

fn line(ev: &Ev, a: &Expr, b: &Expr, takes: Option<&Expr>, span: Span) -> Result<Glue, Option<Diag>> {
    let bad = |m: String, fix: String| Some(Diag::error("E0647", m, span).fix(fix));
    let value = |e: &Expr| ev.eval(e, None, false).map_err(|f| if let crate::Fail::D(d) = f { Some(d) } else { None });
    let part = |e: &Expr| match value(e)? {
        Value::Part(i) => Ok(i),
        Value::Feature(PartRef::Other(i), _) | Value::Faces(PartRef::Other(i), _, _) => Err(bad(format!("`{}` is not a part: glue joins two parts, wherever they touch", crate::expr::render(e)), format!("name the part: `{}`", ev.parts[i].name))),
        o => Err(bad(format!("glue joins two parts, got {}", o.describe()), "e.g. `glue shelf to wall 15 MPa`".into())),
    };
    let (i, j) = (part(a)?, part(b)?);
    let (pa, pb) = (&ev.parts[i], &ev.parts[j]);
    if i == j {
        return Err(bad(format!("`{}` is one part: glue joins two", pa.name), "make the piece that is glued on a `part` of its own, touching this one".into()));
    }
    let takes = match takes.map(value).transpose()? {
        None => None,
        Some(Value::Num(x, Some(d))) if d == Dim::PRESSURE && x > 0.0 => Some(x),
        Some(o) => return Err(bad(format!("after the parts comes what the glue takes, a stress, got {}", o.describe()), format!("e.g. `glue {} to {} 15 MPa`, off its data sheet (its lap shear strength)", pa.name, pb.name))),
    };
    let (Some(ba), Some(bb)) = (&pa.body, &pb.body) else { return Err(None) };
    let apart = match (ba.bounds(), bb.bounds()) {
        (Some((a, b)), Some((c, d))) => (0..3).any(|k| a[k] > d[k] + 0.5 || c[k] > b[k] + 0.5),
        _ => false,
    };
    if apart {
        return Err(bad(format!("`{}` and `{}` do not lie on each other, so there is nothing to glue", pa.name, pb.name), "move one until a face of it lies on a face of the other".into()));
    }
    Ok(Glue { parts: (i, j), names: (pa.name.clone(), pb.name.clone()), takes, span })
}

/// The glued joints, for the digest.
pub fn digest_lines(m: &Model) -> String {
    if m.glues.is_empty() {
        return String::new();
    }
    let mut o = String::from("\nglue\n");
    for g in &m.glues {
        o += &format!("  {} to {}: {}\n", g.names.0, g.names.1, g.takes.map_or("what it takes is not said, so how strong the joint is stays open (`… 15 MPa` after the parts, off its data sheet)".into(), |t| format!("takes {} MPa; {LEAVES}", trim(t))));
    }
    o
}
