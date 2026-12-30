//! Moulded and cast parts: whether the mould opens, the part comes out, and it fills evenly.

use super::cutter::{by_face, names, seen, way};
use super::shape::{Of, Shape, Spot, lean};
use super::{Report, mm, rules};
use crate::material::{Class, Made, Material};
use ploceus_geom::Vec3;
use ploceus_kernel::FaceId;

pub fn look(s: &Shape, m: &Material, made: Made, r: &mut Report) {
    let total: f64 = s.spots.iter().map(|x| x.area).sum();
    let ways: Vec<Vec3> = s.directions().into_iter().step_by(2).collect();
    // The way it opens: the least left caught, then the most of it looking that way (the shallowest).
    // (Slanted teeth turn out of their mould as a thread does; straight ones have to slide.)
    let turns: Vec<bool> = s.spots.iter().map(|x| s.kinds[x.face.ix()] == Of::Tooth { straight: false }).collect();
    let caught = |a: &Vec3| -> Vec<usize> { s.each(|i| !turns[i] && !seen(s, &s.spots[i], *a) && !seen(s, &s.spots[i], -*a)).into_iter().enumerate().filter(|x| x.1).map(|x| x.0).collect() };
    let each = ploceus_kernel::par::map(&ways, caught);
    let area = |v: &[usize]| -> f64 { v.iter().map(|&i| s.spots[i].area).sum() };
    let facing = |a: Vec3| -> f64 { s.spots.iter().map(|x| x.area * x.n.dot(a).abs()).sum() };
    let Some(k) = (0..ways.len()).min_by(|&i, &j| {
        let round = |v: &[usize]| (area(v) / (0.01 * total)).round();
        round(&each[i]).total_cmp(&round(&each[j])).then(facing(ways[j]).total_cmp(&facing(ways[i])))
    }) else {
        return;
    };
    let a = ways[k];
    let word = if made == Made::Cast { "die" } else { "mould" };
    r.takes = format!("a {word} that opens along {}", way(a).trim_start_matches(['+', '-']));
    // (Rubber is pulled off over what would catch a hard part, and clay shrinks clear of a plaster
    // mould that comes apart in pieces.)
    let soft = matches!(m.class, Class::Rubber | Class::Ceramic);
    let v = by_face(s, &each[k]);
    if !soft && !v.is_empty() {
        let lost: f64 = v.iter().map(|x| x.1).sum();
        r.add("W0772", "Caught in the mould", &v.iter().map(|x| x.2).collect::<Vec<_>>(), format!("caught in the {word} whichever way it opens: {} ({} mm²)", names(s, v.iter().map(|x| x.0)), mm(lost)), "open it towards the way the mould parts, cut a window under it, or pay for a slide".into());
    } else if !soft {
        r.ok("nothing caught in the mould");
    }
    if !soft {
        draft(s, m, a, &each[k], r);
    }
    walls(s, m, r);
}

fn draft(s: &Shape, m: &Material, a: Vec3, caught: &[usize], r: &mut Report) {
    let d = rules::draft(m);
    let mut is = vec![false; s.spots.len()];
    caught.iter().for_each(|&i| is[i] = true);
    let mut by: std::collections::BTreeMap<u32, (f64, Vec3, f64, f64, f64)> = Default::default();
    // (Teeth and the relief of a texture are left without: leaning them would spoil them.)
    for (i, x) in s.spots.iter().enumerate().filter(|x| s.body(x.1.face)) {
        let z = x.p.dot(a);
        let e = by.entry(x.face.0).or_insert((0.0, x.p, 90.0, z, z));
        (e.3, e.4) = (e.3.min(z), e.4.max(z));
        let l = lean(x.n, a);
        if !is[i] && l < d.least - 0.05 {
            e.0 += x.area;
            e.2 = e.2.min(l);
        }
    }
    // (A round face lies along the pull only in a line; an edge a millimetre high slides out.)
    let mut whole: std::collections::BTreeMap<u32, f64> = Default::default();
    s.spots.iter().for_each(|x: &Spot| *whole.entry(x.face.0).or_default() += x.area);
    let mut v: Vec<_> = by.into_iter().filter(|(f, e)| e.0 > 0.5 * whole[f] && e.4 - e.3 > 1.0).collect();
    if v.is_empty() {
        r.ok(format!("draft of {}° or more", mm(d.least)));
        return;
    }
    v.sort_by(|x, y| y.1.0.total_cmp(&x.1.0));
    let area: f64 = v.iter().map(|x| x.1.0).sum();
    r.add(
        "W0770",
        "Walls with no draft",
        &v.iter().map(|x| x.1.1).collect::<Vec<_>>(),
        format!("straight along the way the mould opens, so it scrapes and sticks: {} ({} mm²)", names(s, v.iter().map(|x| FaceId(x.0))), mm(area)),
        format!("lean them {}° ({}° at least): `draft {}` on the feature", mm(d.good), mm(d.least), mm(d.good)),
    );
}

fn walls(s: &Shape, m: &Material, r: &mut Report) {
    let lim = rules::walls(m);
    let mut t: Vec<(f64, f64, Vec3, FaceId)> = {
        // A face with a texture on it is as thick as it is straight through.
        let under: Vec<bool> = s.textured();
        let through = s.through();
        let k = s.each(|i| if under[s.spots[i].face.ix()] { through[i] } else { s.thick(i) });
        s.spots.iter().zip(k).filter(|(x, _)| s.body(x.face)).filter_map(|(x, k)| k.map(|k| (k, x.area, x.p, x.face))).collect()
    };
    t.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = t.iter().map(|x| x.1).sum();
    if total <= 0.0 {
        return;
    }
    let mut sum = 0.0;
    let usual = t.iter().find(|x| { sum += x.1; sum >= 0.5 * total }).map_or(0.0, |x| x.0);
    // (Near an edge the ball is small however solid the part is: straight through tells then.)
    let usual = {
        let through = s.through();
        let mut t: Vec<(f64, f64)> = s.spots.iter().enumerate().filter(|(_, x)| s.body(x.face)).filter_map(|(i, x)| through[i].map(|k| (k, x.area))).collect();
        t.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (half, mut sum) = (0.5 * t.iter().map(|x| x.1).sum::<f64>(), 0.0);
        usual.max(t.iter().find(|x| { sum += x.1; sum >= half }).map_or(0.0, |x| x.0))
    };
    // (The ball at a rounded edge is small: thin is what is thin straight through.)
    let w = super::thin(s, lim.least, &|_| false);
    if let Some((k, at, face)) = w.first() {
        let mut spots = vec![*at];
        spots.extend(w.iter().skip(1).map(|x| x.1));
        r.add("W0771", "Walls too thin to fill", &spots, format!("a wall {} mm thick at `{face}`: under {} mm {} does not fill", mm(*k), mm(lim.least), m.name), format!("{} mm or more", mm(lim.least)));
    }
    // (Where nearly all of it is teeth, as a worm's, what is left does not say what is usual.)
    let mostly = total > 0.3 * s.spots.iter().map(|x| x.area).sum::<f64>();
    let heavy: Vec<_> = t.iter().rev().take_while(|x| lim.most.is_some_and(|k| x.0 > k + 1e-2) || mostly && x.0 > lim.uneven * usual).collect();
    let area: f64 = heavy.iter().map(|x| x.1).sum();
    if area > (0.02 * total).max(2.0) {
        let k = heavy[0].0;
        let at: Vec<Vec3> = heavy.iter().map(|x| x.2).step_by((heavy.len() / 12).max(1)).collect();
        let where_ = names(s, heavy.iter().map(|x| x.3).take(40));
        let solid = lim.most.is_some_and(|x| usual > x);
        r.add(
            "W0771",
            if solid { "Too thick to mould" } else { "Uneven walls" },
            &at,
            match lim.most {
                Some(most) if k > most + 1e-2 => format!("{} mm thick at {where_}: over {} mm {} sinks and warps as it cools", mm(k), mm(most), m.name),
                _ => format!("{} mm thick at {where_}, where most of it is {} mm: it cools last, and sinks or holds voids", mm(k), mm(usual)),
            },
            format!("hollow it to one wall of {} mm, with ribs half as thick for stiffness", mm(match lim.most { Some(most) if usual > most => 0.5 * (lim.least + most), _ => usual })),
        );
    } else if w.is_empty() {
        r.ok(format!("walls of {} mm that fill evenly", mm(usual)));
    }
}
