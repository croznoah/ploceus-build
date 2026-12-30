//! The printer ([`ploceus_parts::printer`]), and whether the parts fit its bed.

pub use ploceus_parts::printer::*;
use crate::Ev;
use ploceus_lang::ast::{File, Item};
use ploceus_lang::diag::Diag;
use ploceus_lang::units::trim;

/// W0620: a made part larger than the bed, in any upright orientation it could be printed in
/// as modelled (turned about z by a quarter turn included). W0630 when the bed is the one
/// Ploceus assumed (no `bed:` given): the same test, saying the bed is a guess and how to give
/// the real one.
pub fn bed_fit(ev: &Ev, file: &File, p: &Printer) -> Vec<Diag> {
    let assumed = !p.given.contains(&"bed");
    let mut out = Vec::new();
    for (i, pm) in ev.parts.iter().enumerate().filter(|(_, x)| !x.given && !x.fixed && crate::material::is_printed(x)) {
        let Some((lo, hi)) = ev.parts.bounds(i) else { continue };
        let d = hi - lo;
        let part = file.items.iter().find_map(|i| if let Item::Part(q) = i && q.name.name == pm.name { Some(q) } else { None });
        let side = crate::printing::side_for(pm, &[], None).0;
        if let Some(s) = p.sides.iter().find(|(n, _)| *n == pm.name).map(|x| &x.1).filter(|s| crate::printing::pose::names_face(s))
            && pm.body.is_some()
            && crate::printing::pose::on_face(pm, s).is_none()
        {
            let at = part.and_then(|q| q.modifiers.iter().find(|(k, _)| k.name == "print")).and_then(|(_, v)| v.as_ref()).map(|v| v.span).unwrap_or_default();
            out.push(
                Diag::error("E0108", format!("`print: {s}`: `{}` has no flat face `{s}` to lie on", pm.name), at)
                    .fix("name a flat face as `feature.face` (`print: body.side(+x)`, `print: tie.bottom`), or a side: +x, -x, +y, -y, +z, -z, `flipped`, `auto`"),
            );
        }
        let pose = pose_of(pm, &side);
        if lies_on(pm, &side, &p.bed) {
            continue;
        }
        let span = part.map(|q| q.name.span).unwrap_or_default();
        let how = if side == "-z" { String::new() } else { format!(" (printed with its {side} side down: {} x {} x {} mm on the bed)", trim(pose[0]), trim(pose[1]), trim(pose[2])) };
        // Laid on another side, it may fit: say which, and only if it does.
        let other = ["-z", "-y", "-x"].into_iter().find(|s| s.trim_start_matches('-') != side.trim_start_matches(['+', '-']) && fits(&print_pose([d.x, d.y, d.z], s), &p.bed));
        let fix = match other {
            Some("-z") => format!("print it as modelled (remove `print: {side}`), where it fits, or make it smaller"),
            Some(s) => {
                let q = print_pose([d.x, d.y, d.z], s);
                format!("print it on its side with `{} print: {s} {{` ({} x {} x {} mm on the bed, which fits), or make it smaller", pm.opening(), trim(q[0]), trim(q[1]), trim(q[2]))
            }
            None => "make it smaller, or split it into parts that join (`ploceus split`, a joint, screws): it does not fit lying on any side".to_string(),
        };
        if assumed {
            // The smallest common bed it fits on as it prints: the agent writes its own.
            let need = |k: usize| [180.0, 220.0, 256.0, 300.0, 350.0, 400.0, 500.0, 1000.0].into_iter().find(|b| *b >= pose[k] - 1e-6).unwrap_or(pose[k].ceil());
            // Never smaller than the bed assumed: only the sizes it does not fit grow.
            let (bx, by) = (need(0).max(need(1)).max(p.bed[0]).max(p.bed[1]), need(2).max(p.bed[2]));
            let bed = format!("printer {{ bed: size({}, {}, {}) }}", trim(bx), trim(bx), trim(by));
            out.push(
                Diag::warning(
                    "W0630",
                    format!("`{}` is {} x {} x {} mm{how} and does not fit the {} bed Ploceus assumed ({}), whichever way it is turned", pm.name, trim(d.x), trim(d.y), trim(d.z), p.bed_text(), if p.written { "the printer gives no `bed:`" } else { "no printer given" }),
                    span,
                )
                .path(pm.name.clone())
                .fix(if p.written {
                    format!("if your printer's bed is larger, give it in the design's one `printer` block, keeping its other fields: `{bed}` (a bed it fits on as it prints); otherwise {fix}")
                } else {
                    format!("if your printer's bed is larger, write it: `{bed}` (a bed it fits on as it prints); otherwise {fix}")
                }),
            );
            continue;
        }
        out.push(
            Diag::warning("W0620", format!("`{}` is {} x {} x {} mm{how} and does not fit the {} bed, whichever way it is turned", pm.name, trim(d.x), trim(d.y), trim(d.z), p.bed_text()), span)
                .path(pm.name.clone())
                .fix(fix),
        );
    }
    out
}
