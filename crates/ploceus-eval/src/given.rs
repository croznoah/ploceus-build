//! Parts that are not made here are of two kinds: `bought` (part of the design: a wheel, a motor)
//! and `reference` (not part of it: the table it clamps to, the phone it holds). W0555 is a
//! `reference` that reads as part of the design.

use crate::motion::{Joint, JointKind};
use crate::{Ev, PartModel};
use ploceus_geom::Vec3;
use ploceus_lang::Diag;
use ploceus_lang::ast::{File, Item};

/// What is part of the thing it is in and next to nothing by itself, by a word of its name. (A
/// shaft, a rod, a board, a battery may as well be what a design is for.)
const PIECES: [&str; 25] = [
    "wheel", "wheels", "tyre", "tyres", "tire", "tires", "caster", "casters", "castor", "castors", "axle", "axles", "suspension", "shock", "shocks", "damper", "dampers", "bearing", "bearings", "pulley", "pulleys", "magnet", "magnets", "standoff", "standoffs",
];

type Box3 = (Vec3, Vec3);

/// Whether two boxes come within `gap` of each other.
fn near(a: &Box3, b: &Box3, gap: f64) -> bool {
    (0..3).all(|k| a.0[k] <= b.1[k] + gap && b.0[k] <= a.1[k] + gap)
}

/// Whether the line through `o` along `d` passes through a box.
fn pierces(b: &Box3, o: Vec3, d: Vec3) -> bool {
    let (mut from, mut to) = (f64::NEG_INFINITY, f64::INFINITY);
    for k in 0..3 {
        if d[k].abs() < 1e-9 {
            if o[k] < b.0[k] || o[k] > b.1[k] {
                return false;
            }
            continue;
        }
        let (s, t) = ((b.0[k] - o[k]) / d[k], (b.1[k] - o[k]) / d[k]);
        (from, to) = (from.max(s.min(t)), to.min(s.max(t)));
    }
    from <= to
}

/// W0555 for each `reference` that reads as part of the design, the copies of one together. One
/// that is `fixed`, `endless` or `dropped` is said to be of the world.
pub(crate) fn unsaid(ev: &mut Ev, file: &File, joints: &[Joint]) {
    let own = ev.components.own_entries();
    let boxes: Vec<Option<Box3>> = (0..ev.parts.len()).map(|i| ev.parts.bounds(i)).collect();
    let mut found: Vec<(String, String, Vec<String>, ploceus_lang::Span)> = Vec::new();
    for item in &file.items {
        let Item::Part(p) = item else { continue };
        let Some(i) = ev.part_index.get(&p.name.name).copied() else { continue };
        let Some(b) = boxes.get(i).copied().flatten() else { continue };
        let pm: &PartModel = &ev.parts[i];
        if !pm.outside() || pm.fixed || p.modifiers.iter().any(|(k, _)| matches!(k.name.as_str(), "endless" | "dropped")) {
            continue;
        }
        let design = |gap: f64| -> Vec<Box3> { (0..ev.parts.len()).filter(|&k| !ev.parts[k].outside() && !ev.parts[k].fixed).filter_map(|k| boxes[k]).filter(|d| near(&b, d, gap)).collect() };
        // On an axle of the design: it turns about a line through it and through a part there.
        let turns = joints.iter().any(|j| {
            j.part == pm.name && matches!(j.kind, JointKind::Hinge | JointKind::Screw) && pierces(&b, j.point, j.axis) && design(2.0).iter().any(|d| pierces(d, j.point, j.axis))
        });
        let word = || pm.name.split(|c: char| !c.is_ascii_alphabetic()).find(|w| PIECES.contains(&w.to_ascii_lowercase().as_str())).filter(|_| !design(1.0).is_empty());
        // (What a design holds is in the catalogue too: a phone, a tablet.)
        let listed = || crate::stdparts::bought(ev, p, &own).filter(|it| crate::sockets::device_by_name(&it.entry.name).is_none() && !design(5.0).is_empty());
        let why = if turns {
            "it turns on an axle in it".to_string()
        } else if let Some(w) = word() {
            {
            let w = w.to_ascii_lowercase();
            let w = w.trim_end_matches('s');
            format!("{} {w} on it", if w.starts_with('a') { "an" } else { "a" })
        }
        } else if let Some(it) = listed() {
            format!("from the catalogue: {}", it.label())
        } else {
            continue;
        };
        let stem = crate::guide::stem(&pm.name);
        match found.iter_mut().find(|f| f.0 == stem && f.1 == why) {
            Some(f) => f.2.push(pm.name.clone()),
            None => found.push((stem, why, vec![pm.name.clone()], p.name.span)),
        }
    }
    for (_, why, names, span) in found {
        let (first, n) = (&names[0], names.len());
        let list = names.iter().take(4).map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ") + &if n > 4 { format!(" and {} more", n - 4) } else { String::new() };
        let (is, it) = if n == 1 { ("is a `reference`, but it reads", "it is") } else { ("are each a `reference`, but they read", "they are") };
        ev.diags.push(
            Diag::warning("W0555", format!("{list} {is} as part of the design ({why}): {it} not on the list to buy, not weighed and left out of the assembly"), span)
                .path(first.clone())
                .fix(format!("if it is still there when the finished thing is picked up and carried away, write `part {first} bought … {{`. If it is only what the design goes on or is for, keep it: `accept W0555 {first} \"what it is\"`")),
        );
    }
}

#[cfg(test)]
mod tests {
    /// The parts W0555 names in a design.
    fn named(src: &str) -> Vec<String> {
        crate::evaluate(src).diags.iter().filter(|d| d.code == "W0555").map(|d| d.message.clone()).collect()
    }

    const DECK: &str = "part deck material PETG {\n  body = box(160, 80, h: 12) at {x: 0, y: 0, z: 34}\n}\n";

    #[test]
    fn a_reference_that_is_part_of_the_design_is_said() {
        let wheels = |word: &str| format!("{DECK}for i in 1..2 {{\n  part wheel[i] {word} {{ tyre = cylinder(d: 80, h: 16) at {{x: 0, y: if i == 1 then 57 else -41, z: 40}} along -y }}\n}}\n");
        let said = named(&wheels("reference"));
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with("`wheel1`, `wheel2` are each a `reference`"), "{said:?}");
        assert!(named(&wheels("bought")).is_empty());
        assert!(named(&wheels("reference fixed")).is_empty(), "of the world");
        // What it stands on and what it holds are neither.
        assert!(named(&format!("{DECK}part table reference {{ top = box(300, 300, h: 20) at {{x: 0, y: 0, z: 14}} }}\npart phone reference {{ p = std.phone() at {{x: 0, y: 0, z: 46}} }}\n")).is_empty());
        assert_eq!(named(&format!("{DECK}part motor reference {{ m = std.nema17() on deck.body.bottom }}\n")).len(), 1, "from the catalogue");
    }
}
