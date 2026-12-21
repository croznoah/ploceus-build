//! Automatic roots and drafts for ribs, webs and bosses: `root: auto` rounds the foot by the
//! usual proportion of the feature's thickness (a quarter of a rib's or web's thickness; a quarter of a
//! boss's diameter, at most a third of its height), and `draft auto` leans the sides by the
//! usual 1 degree. A boss whose root round is as tall as the boss (W0652) is all round and no
//! post.

use crate::Fail;
use crate::expr::{Args, R};
use crate::value::Value;
use ploceus_lang::Diag;
use ploceus_lang::diag::Span;
use ploceus_lang::units::trim;

/// `root: auto`, before the feature's thickness is known.
pub(crate) const AUTO: f64 = -1.0;

/// The draft `draft auto` gives, degrees.
pub(crate) const AUTO_DRAFT_DEG: f64 = 1.0;

/// `root:` on a rib, web or boss: 0 when absent, `AUTO`, or the radius.
pub(crate) fn root_arg(a: &mut Args, s: Span) -> R<f64> {
    match a.take(Some("root"), None) {
        None => Ok(0.0),
        Some((Value::Words(w), _)) if w.len() == 1 && w[0] == "auto" => Ok(AUTO),
        Some((Value::Feature(_, n), _)) if n == "auto" => Ok(AUTO),
        Some((v, vs)) => {
            let r = crate::expr::as_len(&v, vs)?;
            if r < 0.0 {
                return Err(Fail::D(Diag::error("E0324", format!("root must be positive (got {} mm)", trim(r)), s).fix("`root: 1`, or `root: auto` for the usual proportion")));
            }
            Ok(r)
        }
    }
}

/// The root `root: auto` gives a rib or web `t` thick (a half leaves too little of the side
/// near a rib's tip to round along).
pub(crate) fn rib_root(t: f64) -> f64 {
    ((0.25 * t).max(0.3) * 10.0).round() / 10.0
}

/// The root `root: auto` gives a boss `d` across and `h` tall (when known).
pub(crate) fn boss_root(d: f64, h: Option<f64>) -> f64 {
    let r = (0.25 * d).max(0.5);
    let r = match h {
        Some(h) => r.min(h / 3.0),
        None => r,
    };
    (r * 10.0).floor() / 10.0
}

/// The words a digest line shows for a root.
pub(crate) fn shown(root: f64) -> String {
    if root == AUTO {
        " root auto".to_string()
    } else if root > 0.0 {
        format!(" root r{}", trim(root))
    } else {
        String::new()
    }
}

/// W0652: a boss `h` tall whose root round is as tall as it or taller.
pub(crate) fn boss_root_too_tall(name: &str, part: &str, d: f64, h: f64, root: f64, span: Span) -> Option<Diag> {
    (root >= h - 1e-9).then(|| {
        Diag::warning("W0652", format!("the root round of boss `{name}` ({} mm) is as tall as the boss ({} mm): it is all round and no post, and nothing is left straight to take a screw or a pin", trim(root), trim(h)), span)
            .path(format!("{part}.{name}"))
            .fix(format!("`root: {}` (a quarter of its diameter, at most a third of its height), or `root: auto`", trim(boss_root(d, Some(h)))))
    })
}
