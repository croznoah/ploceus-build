//! The tools a design takes to put together, from the drives of its screws and what else is
//! bought for it.

use crate::Model;
use ploceus_lang::units::trim;

#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    /// "Hex key".
    pub name: &'static str,
    /// "2 mm and 2.5 mm"; what it is for, of one that comes in no sizes.
    pub size: String,
}

/// Each tool once, with all the sizes it is needed in, smallest first.
pub fn tools(m: &Model) -> Vec<Tool> {
    // (Name, size to order by, size as said.)
    let mut need: Vec<(&'static str, f64, String)> = Vec::new();
    for l in &m.hardware {
        let dim = |n: &str| l.dims.iter().find(|d| d.0 == n).map(|d| d.1);
        let words = format!("{} {}", l.words, l.title.as_deref().unwrap_or("")).to_lowercase();
        let has = |w: &[&str]| w.iter().any(|w| words.contains(w));
        let inch = dim("tpi").is_some();
        let across = |v: f64| if inch { format!("{} in", fraction(v / 25.4)) } else { format!("{} mm", trim(v)) };
        match l.kind.as_str() {
            "screw" | "set_screw" | "shoulder_screw" | "wood_screw" => {
                if let Some(t) = dim("torx") {
                    need.push(("Torx driver", t, format!("T{}", trim(t))));
                } else if let Some(d) = dim("drive") {
                    need.push(("Hex key", d, across(d)));
                } else if let Some(r) = dim("recess") {
                    let cross = if has(&["pozi"]) { "PZ" } else { "PH" };
                    need.push(("Screwdriver", r, format!("{} {cross}{}", if cross == "PZ" { "Pozidriv" } else { "Phillips" }, trim(r))));
                } else if let Some(f) = dim("flats") {
                    need.push(("Wrench", f, across(f)));
                } else if l.kind == "wood_screw" {
                    need.push(("Screwdriver", 99.0, "to fit the wood screws".into()));
                }
            }
            // (One in a pocket is held by that.)
            "nut" | "flange_nut" if l.at.is_empty() => need.extend(dim("flats").map(|f| ("Wrench", f, across(f)))),
            "insert" if has(&["heat", "pem", "spirol"]) => need.push(("Soldering iron", 0.0, "melts the inserts in".into())),
            "rivet" => need.push(("Rivet gun", 0.0, "for the blind rivets".into())),
            "clip" if has(&["circlip", "retaining ring", "snap ring"]) => need.push(("Circlip pliers", 0.0, "for the retaining rings".into())),
            _ => {}
        }
    }
    let clamped = |g: &&crate::glues::Glue| g.with.as_ref().and_then(|w| w.kind).is_some_and(|k| k.then.starts_with("Clamp"));
    if let Some(g) = m.glues.iter().find(clamped) {
        need.push(("Clamps", 0.0, format!("until the {} holds", g.with.as_ref().and_then(|w| w.kind).map_or("glue", |k| k.name))));
    }
    need.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out: Vec<(&'static str, Vec<String>)> = Vec::new();
    for (name, _, size) in need {
        match out.iter_mut().find(|o| o.0 == name) {
            Some(o) if o.1.contains(&size) => {}
            Some(o) => o.1.push(size),
            None => out.push((name, vec![size])),
        }
    }
    out.sort_by_key(|o| o.0);
    out.into_iter().map(|(name, sizes)| Tool { name, size: crate::guide::list(&sizes) }).collect()
}

/// 0.15625 → "5/32", to the nearest 64th.
fn fraction(x: f64) -> String {
    let (mut n, mut d) = ((x * 64.0).round() as u32, 64);
    while n % 2 == 0 && d > 1 {
        (n, d) = (n / 2, d / 2);
    }
    match (n / d, n % d) {
        (w, 0) => w.to_string(),
        (0, n) => format!("{n}/{d}"),
        (w, n) => format!("{w} {n}/{d}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tool_once_with_its_sizes() {
        let m = crate::evaluate("design d \"d\"\nprinter { material: PLA }\npart a { b = box(60, 60, h: 10) }\npart c { b = box(20, 20, h: 5) at {z: 10} }\nglue a to c with wood_glue\nhardware M4x12 socket head screw x2\nhardware M3x8 button head screw x1\nhardware M3x10 pan head screw x4\nhardware M5 nut x2\nhardware M3 heat-set insert x4\n");
        let t: Vec<(&str, String)> = tools(&m).into_iter().map(|t| (t.name, t.size)).collect();
        assert_eq!(
            t,
            [("Clamps", "until the wood glue holds".to_string()), ("Hex key", "2 mm and 3 mm".into()), ("Screwdriver", "Phillips PH1".into()), ("Soldering iron", "melts the inserts in".into()), ("Wrench", "8 mm".into())],
            "{:?}",
            m.diags
        );
        assert_eq!((fraction(0.15625), fraction(0.5), fraction(1.25)), ("5/32".into(), "1/2".into(), "1 1/4".into()));
    }
}
