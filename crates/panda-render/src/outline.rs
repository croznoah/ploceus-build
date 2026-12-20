//! What a silhouette's outline is, as numbers an agent can read: how much of its convex hull it
//! fills, its notches (the gaps between ears, between legs, under an arch) and where each one
//! is, and its holes (a handle's eye, a window right through). A cat's head reads as two
//! notches-worth of ears at the top; a box reads as none.

/// One notch: a gap between the outline and its convex hull.
#[derive(Clone, Debug, PartialEq)]
pub struct Notch {
    /// Its share of the hull's area (0..1).
    pub share: f64,
    /// Which side of the outline it is on: "top", "bottom", "left", "right", "top-left", ….
    pub side: &'static str,
    /// How far it reaches in from the hull, as a share of the outline's height or width
    /// across that side (0..1).
    pub depth: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    /// Covered area over the convex hull's (1: convex).
    pub solidity: f64,
    /// Width over height of the covered box.
    pub aspect: f64,
    /// Notches of at least 1% of the hull, largest first.
    pub notches: Vec<Notch>,
    /// Enclosed gaps of at least 0.2% of the covered area.
    pub holes: usize,
}

/// The convex hull (counter-clockwise in image coordinates) of the covered pixels' corners.
fn hull(mask: &[bool], w: usize, h: usize) -> Vec<(f64, f64)> {
    let mut pts: Vec<(f64, f64)> = Vec::new();
    for y in 0..h {
        let row = &mask[y * w..(y + 1) * w];
        let (Some(a), Some(b)) = (row.iter().position(|&c| c), row.iter().rposition(|&c| c)) else { continue };
        for (x, yy) in [(a, y), (a, y + 1), (b + 1, y), (b + 1, y + 1)] {
            pts.push((x as f64, yy as f64));
        }
    }
    pts.sort_by(|p, q| p.partial_cmp(q).unwrap());
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: (f64, f64), a: (f64, f64), b: (f64, f64)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower: Vec<(f64, f64)> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(f64, f64)> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Connected regions of `set` (4-neighbour), each as its pixel indices.
fn regions(set: &[bool], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut seen = vec![false; set.len()];
    let mut out = Vec::new();
    for start in 0..set.len() {
        if !set[start] || seen[start] {
            continue;
        }
        let mut stack = vec![start];
        seen[start] = true;
        let mut reg = Vec::new();
        while let Some(i) = stack.pop() {
            reg.push(i);
            let (x, y) = (i % w, i / w);
            let mut go = |j: usize| {
                if set[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                go(i - 1);
            }
            if x + 1 < w {
                go(i + 1);
            }
            if y > 0 {
                go(i - w);
            }
            if y + 1 < h {
                go(i + w);
            }
        }
        out.push(reg);
    }
    out
}

/// The outline of a covered mask (`w x h`, row 0 at the top). None when nothing is covered.
pub fn stats(mask: &[bool], w: usize, h: usize) -> Option<Stats> {
    let area = mask.iter().filter(|&&c| c).count();
    if area == 0 || mask.len() != w * h {
        return None;
    }
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
    for (i, _) in mask.iter().enumerate().filter(|(_, c)| **c) {
        let (x, y) = (i % w, i / w);
        x0 = x0.min(x);
        x1 = x1.max(x);
        y0 = y0.min(y);
        y1 = y1.max(y);
    }
    let (bw, bh) = ((x1 - x0 + 1) as f64, (y1 - y0 + 1) as f64);
    let poly = hull(mask, w, h);
    // The hull is convex: each row's pixel centres inside it are one run, between the two
    // edges crossing that row.
    let mut in_hull = vec![false; w * h];
    for y in 0..h {
        let yc = y as f64 + 0.5;
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        let n = poly.len();
        for i in 0..n {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            if (a.1 > yc) != (b.1 > yc) {
                let x = a.0 + (b.0 - a.0) * (yc - a.1) / (b.1 - a.1);
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
        if lo < hi {
            for x in (lo - 0.5).ceil().max(0.0) as usize..w {
                let xc = x as f64 + 0.5;
                if xc >= hi {
                    break;
                }
                in_hull[y * w + x] = xc > lo;
            }
        }
    }
    let hull_area = in_hull.iter().filter(|&&c| c).count().max(area);
    // Background: regions that reach the border are outside; the rest are holes.
    let bg: Vec<bool> = mask.iter().map(|c| !c).collect();
    let mut holes = 0;
    let mut hole_px = vec![false; w * h];
    for r in regions(&bg, w, h) {
        let border = r.iter().any(|&i| {
            let (x, y) = (i % w, i / w);
            x == 0 || y == 0 || x + 1 == w || y + 1 == h
        });
        if !border {
            for &i in &r {
                hole_px[i] = true;
            }
            if r.len() as f64 >= 0.002 * area as f64 {
                holes += 1;
            }
        }
    }
    // Notches: in the hull, not covered, not a hole.
    let gap: Vec<bool> = (0..w * h).map(|i| in_hull[i] && !mask[i] && !hole_px[i]).collect();
    let (cx, cy) = ((x0 + x1) as f64 * 0.5 + 0.5, (y0 + y1) as f64 * 0.5 + 0.5);
    let mut notches: Vec<Notch> = regions(&gap, w, h)
        .into_iter()
        .filter(|r| r.len() as f64 >= 0.01 * hull_area as f64)
        .map(|r| {
            let n = r.len() as f64;
            let (mx, my) = r.iter().fold((0.0, 0.0), |(a, b), &i| (a + (i % w) as f64 + 0.5, b + (i / w) as f64 + 0.5));
            let (dx, dy) = ((mx / n - cx) / bw, (my / n - cy) / bh);
            let ang = (-dy).atan2(dx).to_degrees();
            let side = match ang {
                a if (-22.5..22.5).contains(&a) => "right",
                a if (22.5..67.5).contains(&a) => "top-right",
                a if (67.5..112.5).contains(&a) => "top",
                a if (112.5..157.5).contains(&a) => "top-left",
                a if (-67.5..-22.5).contains(&a) => "bottom-right",
                a if (-112.5..-67.5).contains(&a) => "bottom",
                a if (-157.5..-112.5).contains(&a) => "bottom-left",
                _ => "left",
            };
            // Depth: across the side it opens on, how far the gap reaches in.
            let depth = match side {
                "top" | "bottom" => {
                    let (a, b) = r.iter().fold((usize::MAX, 0), |(a, b), &i| (a.min(i / w), b.max(i / w)));
                    (b - a + 1) as f64 / bh
                }
                "left" | "right" => {
                    let (a, b) = r.iter().fold((usize::MAX, 0), |(a, b), &i| (a.min(i % w), b.max(i % w)));
                    (b - a + 1) as f64 / bw
                }
                _ => {
                    let (a, b) = r.iter().fold((usize::MAX, 0), |(a, b), &i| (a.min(i / w), b.max(i / w)));
                    let (c, d) = r.iter().fold((usize::MAX, 0), |(a, b), &i| (a.min(i % w), b.max(i % w)));
                    ((b - a + 1) as f64 / bh).min((d - c + 1) as f64 / bw)
                }
            };
            Notch { share: n / hull_area as f64, side, depth }
        })
        .collect();
    notches.sort_by(|a, b| b.share.total_cmp(&a.share));
    Some(Stats { solidity: area as f64 / hull_area as f64, aspect: bw / bh, notches, holes })
}

/// The outline of a mesh seen along `right x up` (orthographic), rasterised `n` cells across
/// its larger side with its proportions kept.
pub fn of_mesh(positions: &[[f64; 3]], triangles: &[[u32; 3]], right: [f64; 3], up: [f64; 3], n: usize) -> Option<Stats> {
    let dot = |p: &[f64; 3], a: [f64; 3]| p[0] * a[0] + p[1] * a[1] + p[2] * a[2];
    let dir = [right[1] * up[2] - right[2] * up[1], right[2] * up[0] - right[0] * up[2], right[0] * up[1] - right[1] * up[0]];
    let (mut lo, mut hi) = ((f64::INFINITY, f64::INFINITY), (f64::NEG_INFINITY, f64::NEG_INFINITY));
    for p in positions {
        lo = (lo.0.min(dot(p, right)), lo.1.min(dot(p, up)));
        hi = (hi.0.max(dot(p, right)), hi.1.max(dot(p, up)));
    }
    if !lo.0.is_finite() || n < 8 {
        return None;
    }
    let k = (n - 4) as f64 / (hi.0 - lo.0).max(hi.1 - lo.1).max(1e-9);
    let px = |p: &[f64; 3]| [(dot(p, right) - lo.0) * k + 2.0, (hi.1 - dot(p, up)) * k + 2.0, dot(p, dir)];
    let mut color = vec![[0.0f32; 3]; n * n];
    let mut depth = vec![f64::INFINITY; n * n];
    for t in triangles {
        let c = t.map(|i| positions[i as usize]);
        let tri = crate::Tri::flat(c.map(|p| px(&p)), c, [1.0; 3]);
        crate::cpu::fill_triangle(&mut color, &mut depth, n, n, &tri, None);
    }
    let mask: Vec<bool> = depth.iter().map(|d| d.is_finite()).collect();
    stats(&mask, n, n)
}

/// One line about an outline: "fills 81% of its hull; 2 notches (top 9% reaching 30% down,
/// bottom 4% …); 1 hole".
pub fn describe(s: &Stats) -> String {
    let notches = if s.notches.is_empty() {
        "no notches".to_string()
    } else {
        let list: Vec<String> = s
            .notches
            .iter()
            .take(4)
            .map(|n| format!("{} {:.0}% of the hull, {:.0}% deep", n.side, n.share * 100.0, n.depth * 100.0))
            .collect();
        format!("{} notch{} ({}{})", s.notches.len(), if s.notches.len() == 1 { "" } else { "es" }, list.join("; "), if s.notches.len() > 4 { "; …" } else { "" })
    };
    format!(
        "fills {:.0}% of its hull, {:.2} wide per tall, {notches}, {} hole{}",
        s.solidity * 100.0,
        s.aspect,
        s.holes,
        if s.holes == 1 { "" } else { "s" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(w: usize, h: usize, f: impl Fn(f64, f64) -> bool) -> Vec<bool> {
        (0..w * h).map(|i| f((i % w) as f64 + 0.5, (i / w) as f64 + 0.5)).collect()
    }

    #[test]
    fn a_square_is_convex_with_no_notches_or_holes() {
        let m = draw(100, 100, |x, y| (20.0..80.0).contains(&x) && (30.0..70.0).contains(&y));
        let s = stats(&m, 100, 100).unwrap();
        assert!(s.solidity > 0.99, "{s:?}");
        assert!((s.aspect - 1.5).abs() < 0.01);
        assert!(s.notches.is_empty() && s.holes == 0, "{s:?}");
    }

    #[test]
    fn a_head_with_two_ears_has_a_notch_between_them_at_the_top() {
        // A round head (r 30 at 50, 60) and two triangular ears on top.
        let ear = |x: f64, y: f64, cx: f64| y > 15.0 && y < 40.0 && (x - cx).abs() < (y - 15.0) * 0.5;
        let m = draw(100, 100, |x, y| (x - 50.0).powi(2) + (y - 60.0).powi(2) < 900.0 || ear(x, y, 30.0) || ear(x, y, 70.0));
        let s = stats(&m, 100, 100).unwrap();
        let top = s.notches.iter().find(|n| n.side == "top").expect("a notch at the top");
        assert!(top.share > 0.03, "{s:?}");
        assert!(top.depth > 0.15, "{s:?}");
        assert_eq!(s.holes, 0);
        // Without ears, a disc: no notch on top.
        let m = draw(100, 100, |x, y| (x - 50.0).powi(2) + (y - 60.0).powi(2) < 900.0);
        let s = stats(&m, 100, 100).unwrap();
        assert!(s.notches.is_empty(), "{s:?}");
    }

    #[test]
    fn a_ring_has_a_hole_and_an_arch_a_notch_at_the_bottom() {
        let m = draw(100, 100, |x, y| {
            let r = ((x - 50.0).powi(2) + (y - 50.0).powi(2)).sqrt();
            (20.0..40.0).contains(&r)
        });
        let s = stats(&m, 100, 100).unwrap();
        assert_eq!(s.holes, 1);
        assert!(s.notches.is_empty(), "the hole is not a notch: {s:?}");
        // An arch: a block with a gap cut up from the bottom.
        let m = draw(100, 100, |x, y| (10.0..90.0).contains(&x) && (20.0..80.0).contains(&y) && !((35.0..65.0).contains(&x) && y > 45.0));
        let s = stats(&m, 100, 100).unwrap();
        assert_eq!(s.notches.len(), 1);
        assert_eq!(s.notches[0].side, "bottom");
        assert!((s.notches[0].depth - 35.0 / 60.0).abs() < 0.05, "{s:?}");
        assert!(describe(&s).contains("1 notch (bottom"), "{}", describe(&s));
    }
}
