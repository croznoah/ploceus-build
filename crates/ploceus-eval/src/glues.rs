//! Parts glued to each other: `glue shelf to wall 15 MPa`. They are one where they touch, and the glue is
//! held against what it takes there, pulled and sheared, over a patch of it: how a corner of it peels, how
//! it ages and how thick it lies are not in that.

use crate::adhesives::{self, Kind};
use crate::value::{PartRef, Value};
use crate::{Ev, Model};
use ploceus_lang::ast::{Adhesive, Expr, File, Item};
use ploceus_lang::units::{Dim, trim};
use ploceus_lang::{Diag, Span};

/// What the figure leaves out, to be said with it.
pub(crate) const LEAVES: &str = "how a corner of it peels, how it ages and how thick it lies are not in this";

#[derive(Clone, Debug)]
pub struct Glue {
    /// The parts, by index in the design, and by name.
    pub parts: (usize, usize),
    pub names: (String, String),
    pub with: Option<With>,
    /// What it takes, MPa, where the design says.
    pub takes: Option<f64>,
    pub span: Span,
}

/// What holds them.
#[derive(Clone, Debug)]
pub struct With {
    /// What to buy: `Superglue`, `Titebond III`.
    pub name: String,
    pub kind: Option<&'static Kind>,
    pub source: Option<String>,
}

pub(crate) fn joined<'a>(glues: &'a [Glue], a: &str, b: &str) -> Option<&'a Glue> {
    glues.iter().find(|g| (g.names.0 == a && g.names.1 == b) || (g.names.0 == b && g.names.1 == a))
}

pub(crate) fn read(ev: &Ev, file: &File) -> (Vec<Glue>, Vec<Diag>) {
    let (mut out, mut diags): (Vec<Glue>, Vec<Diag>) = Default::default();
    for it in &file.items {
        let Item::Glue { a, b, with, takes, span } = it else { continue };
        let with = with.as_ref().map(|w| held_by(w, &mut diags));
        match line(ev, a, b, with, takes.as_ref(), *span) {
            Ok(g) if joined(&out, &g.names.0, &g.names.1).is_some() => diags.push(Diag::error("E0647", format!("`{}` is glued to `{}` twice", g.names.0, g.names.1), *span).fix("keep one of the lines")),
            Ok(g) => out.push(g),
            Err(d) => diags.extend(d),
        }
    }
    (out, diags)
}

fn held_by(w: &Adhesive, diags: &mut Vec<Diag>) -> With {
    let kind = adhesives::kind(&w.name);
    if !w.quoted && adhesives::named(&w.name).is_none() {
        let d = Diag::warning("W0693", format!("`{}` is no kind of glue, tape or paste that is known here", w.name), w.span);
        diags.push(d.fix(match adhesives::near(&w.name) {
            Some(n) => format!("did you mean `{n}`? A product goes in quotes: `with \"{}\"`", w.name),
            None => format!("one of: {}; or a product by its name in quotes, `with \"{}\"`", adhesives::names().join(", "), w.name),
        }));
    }
    // ("superglue" in quotes too, but not "iFixit tape".)
    let mut c = w.name.chars();
    let name = match (c.next(), w.name.chars().nth(1)) {
        (Some(f), Some(n)) if !n.is_uppercase() => f.to_uppercase().chain(c).collect(),
        _ => w.name.clone(),
    };
    With { name, kind, source: w.source.clone() }
}

/// What the glue lines need bought, added to what the design buys.
pub(crate) fn buy(m: &mut Model, bom: &mut Vec<crate::hardware::BomLine>) {
    let held: Vec<(With, Span)> = m.glues.iter().chain(&m.pastes).filter_map(|g| Some((g.with.clone()?, g.span))).collect();
    for (w, span) in held {
        // (Bought by a line of its own too, or said twice, it is that one.)
        let same = |l: &&mut crate::hardware::Line| [Some(&l.words), l.title.as_ref()].into_iter().flatten().any(|t| t.eq_ignore_ascii_case(&w.name));
        if let Some(l) = m.hardware.iter_mut().find(same) {
            l.page = l.page.take().or(w.source.clone());
            l.source = l.source.take().or(w.source);
            l.kind = KIND.into();
            continue;
        }
        let none = crate::hardware::Thing { item: Err(crate::catalog::Miss::Kind(Vec::new())), screw: None, nut: None, insert: None };
        let mut l = crate::hardware::line(&none, span, 1, &w.name, &None);
        (l.kind, l.page, l.source) = (KIND.into(), w.source.clone(), w.source);
        bom.push(crate::hardware::BomLine { count: 1, what: w.name, kind: crate::hardware::BomKind::Bought });
        m.hardware.push(l);
    }
}

/// The `kind` of a bought line that is glue, tape or paste.
pub const KIND: &str = "adhesive";

fn line(ev: &Ev, a: &Expr, b: &Expr, with: Option<With>, takes: Option<&Expr>, span: Span) -> Result<Glue, Option<Diag>> {
    let bad = |m: String, fix: String| Some(Diag::error("E0647", m, span).fix(fix));
    let value = |e: &Expr| ev.eval(e, None, false).map_err(|f| if let crate::Fail::D(d) = f { Some(d) } else { None });
    let part = |e: &Expr| match value(e)? {
        Value::Part(i) => Ok(i),
        Value::Feature(PartRef::Other(i), _) | Value::Faces(PartRef::Other(i), _, _) => Err(bad(format!("`{}` is not a part: glue joins two parts, wherever they touch", crate::expr::render(e)), format!("name the part: `{}`", ev.parts[i].name))),
        o => Err(bad(format!("glue joins two parts, got {}", o.describe()), "e.g. `glue shelf to wall with superglue`".into())),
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
    Ok(Glue { parts: (i, j), names: (pa.name.clone(), pb.name.clone()), with, takes, span })
}

/// The glued joints, for the digest.
pub fn digest_lines(m: &Model) -> String {
    if m.glues.is_empty() && m.pastes.is_empty() {
        return String::new();
    }
    let mut o = String::from("\nglue\n");
    for g in &m.glues {
        let with = g.with.as_ref().map_or(String::new(), |w| format!(" with {}", w.name));
        o += &format!("  {} to {}{with}: {}\n", g.names.0, g.names.1, g.takes.map_or("no strength given (`… 15 MPa` last, off its data sheet, for `assembly_safety`)".into(), |t| format!("takes {} MPa; {LEAVES}", trim(t))));
    }
    for g in &m.pastes {
        o += &format!("  {} to {} with {}: it does not hold them, so no check counts it\n", g.names.0, g.names.1, g.with.as_ref().map_or("", |w| &w.name));
    }
    o
}
