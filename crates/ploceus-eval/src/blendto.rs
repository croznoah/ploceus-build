//! Smooth blends between bodies: `neck_in = blend head to neck 3` fills the crease where two
//! features meet (a head on a neck, a handle growing out of a curved body) with a blend
//! surface that runs along their intersection curve, its section changing as the two
//! surfaces do, trimmed into both. G2 by default (`continuity: G2`): the faces run on into
//! the blend with no jump in curvature; `continuity: G1` gives the rolling-ball round. The
//! same `continuity:` works on any fillet.

use crate::expr::R;
use crate::{Ev, Fail, PartModel};
use ploceus_lang::Diag;
use ploceus_lang::ast::{Clause, Expr, ExprKind};
use ploceus_lang::diag::Span;

/// The continuity a fillet or blend asks for (`true`: G2), and its other clauses.
pub(crate) fn continuity(kind: &str, name: &str, clauses: &[Clause]) -> R<(bool, Vec<Clause>)> {
    let mut g2 = kind == "blend";
    let mut rest = Vec::new();
    for c in clauses {
        if c.kw.name != "continuity" {
            rest.push(c.clone());
            continue;
        }
        if kind != "fillet" && kind != "blend" {
            return Err(Fail::D(
                Diag::error("E0551", format!("a {kind} has no `continuity`: only fillets and blends run smoothly into their faces"), c.kw.span)
                    .fix(format!("leave out `continuity`, or round the edges instead: `{name} = fillet <edges> <size> continuity: G2`")),
            ));
        }
        let word = match &c.value {
            Some(Expr { kind: ExprKind::Words(w), .. }) => w.join(" "),
            _ => String::new(),
        };
        g2 = match word.to_ascii_uppercase().as_str() {
            "G2" => true,
            "G1" => false,
            _ => {
                return Err(Fail::D(
                    Diag::error("E0551", format!("`continuity` is G1 or G2, got `{word}`"), c.value.as_ref().map_or(c.kw.span, |v| v.span))
                        .fix("`continuity: G2` (curvature runs on into the faces, no line in a reflection) or `continuity: G1` (a round: tangent only)"),
                ));
            }
        };
    }
    Ok((g2, rest))
}

/// `continuity` on a shape feature.
pub(crate) fn not_here(span: Span) -> Fail {
    Fail::D(Diag::error("E0551", "`continuity` goes with a fillet or a blend, not a shape", span).fix("round the edges after it: `soft = fillet <edges> 2 continuity: G2`, or `blend <a> to <b> 2` where two features meet"))
}

/// The two features of `blend a to b`, as written.
fn sides(edges: &Expr) -> (String, String) {
    match &edges.kind {
        ExprKind::Call { args, .. } if args.len() == 2 => (crate::expr::render(&args[0].value), crate::expr::render(&args[1].value)),
        _ => ("?".into(), "?".into()),
    }
}

/// `blend a to b <size>`: the fillet of the edges where a face of `a` meets a face of `b`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn blend(ev: &mut Ev, pm: &mut PartModel, name: &str, edges: &Expr, size: &Expr, clauses: &[Clause], g2: bool, span: Span) -> R<String> {
    let (a, b) = sides(edges);
    if a == b {
        return Err(Fail::D(Diag::error("E0551", format!("`blend {a} to {b}` blends a feature into itself"), edges.span).fix("name the two features that meet: `blend head to neck 3`")));
    }
    let before = pm.clone();
    let run = |ev: &mut Ev, pm: &mut PartModel, g2: bool| {
        if g2 { ploceus_kernel::rollball::with_g2(|| ev.dress_inner(pm, name, "fillet", edges, size, clauses, span)) } else { ev.dress_inner(pm, name, "fillet", edges, size, clauses, span) }
    };
    let res = run(ev, pm, g2);
    let s = match res {
        Ok(s) => s,
        Err(Fail::D(d)) if d.code == "E0532" => {
            return Err(Fail::D(
                Diag::error("E0551", format!("`{a}` and `{b}` do not meet in a sharp edge, so there is nothing to blend"), edges.span)
                    .fix(format!("the blend runs where a face of `{a}` meets a face of `{b}`: move them so they overlap (or one stands on the other), or check the names; if they already meet smoothly, leave the blend out")),
            ));
        }
        Err(Fail::D(d)) if g2 => {
            // A G2 blend that cannot be built: say whether the round (G1) builds there, tried.
            let mut trial = before.clone();
            let n = ev.diags.len();
            let g1 = run(ev, &mut trial, false).is_ok();
            ev.diags.truncate(n);
            *pm = before;
            let d = if g1 {
                let line = if clauses.is_empty() && !matches!(size.kind, ExprKind::Range { .. }) { format!("`{name} = blend {a} to {b} {} continuity: G1`", crate::expr::render(size)) } else { "the same line with `continuity: G1`".to_string() };
                d.fix(format!("{line} builds here (a round: tangent to both, curvature jumps where it meets them)"))
            } else {
                d
            };
            return Err(Fail::D(d));
        }
        Err(e) => return Err(e),
    };
    let tier = if g2 { "G2" } else { "G1" };
    // "fillet 3 on 2 edges (…)" -> "blend G2 3 where `head` meets `neck`, on 2 edges (…)".
    let rest = s.strip_prefix("fillet ").unwrap_or(&s);
    let (sz, tail) = rest.split_once(" on ").unwrap_or((rest, ""));
    Ok(format!("blend {tier} {sz} where `{a}` meets `{b}`, on {tail}"))
}

/// `fillet <edges> <size> continuity: G2`. When the G2 fillet cannot be built, the G1 round
/// is tried on a copy of the part, and the refusal says if it builds there (its fix line is
/// then that line).
#[allow(clippy::too_many_arguments)]
pub(crate) fn fillet_g2(ev: &mut Ev, pm: &mut PartModel, name: &str, kind: &str, edges: &Expr, size: &Expr, clauses: &[Clause], span: Span) -> R<String> {
    let before = pm.clone();
    match ploceus_kernel::rollball::with_g2(|| ev.dress_inner(pm, name, kind, edges, size, clauses, span)) {
        Ok(s) => Ok(s.replacen(&format!("{kind} "), &format!("{kind} G2 "), 1)),
        Err(Fail::D(d)) => {
            let mut trial = before.clone();
            let n = ev.diags.len();
            let g1 = ev.dress_inner(&mut trial, name, kind, edges, size, clauses, span).is_ok();
            ev.diags.truncate(n);
            *pm = before;
            let mut d = d;
            if g1 {
                let was = d.fix.take().map(|f| format!("; or {f}")).unwrap_or_default();
                d = d.fix(format!("the same line with `continuity: G1` in place of G2 builds here (a round: tangent to both faces, curvature jumps where it meets them){was}"));
            }
            Err(Fail::D(d))
        }
        Err(e) => Err(e),
    }
}
