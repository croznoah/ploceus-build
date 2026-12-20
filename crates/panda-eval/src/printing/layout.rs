//! Parts laid out on the printer's bed for export: each in its print pose, packed onto as few
//! plates as they fit on, with room between them.
//!
//! Shelf packing, tallest footprint first: rows across the bed, each part turned a quarter
//! turn when that fits better. A part larger than the bed gets a plate of its own (the build
//! has already warned, W0620).

/// Space between parts and from the bed's edge, mm.
pub const GAP: f64 = 5.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// Index into the footprints given.
    pub item: usize,
    pub plate: usize,
    /// The lower-left corner of the part's footprint on the bed, mm.
    pub x: f64,
    pub y: f64,
    /// Turned a quarter turn about z.
    pub turned: bool,
    /// Whether it fits on the bed at all.
    pub fits: bool,
}

/// Places footprints (`[x, y]` sizes) on a bed of `bed` (`[x, y]`): one spot per footprint, in
/// the order given.
pub fn pack(sizes: &[[f64; 2]], bed: [f64; 2]) -> Vec<Spot> {
    let (w, h) = (bed[0] - 2.0 * GAP, bed[1] - 2.0 * GAP);
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    // The longer side across: the shorter side sets the row's depth.
    let shape = |i: usize, turned: bool| if turned { [sizes[i][1], sizes[i][0]] } else { sizes[i] };
    let lie = |i: usize| -> Option<bool> {
        let s = sizes[i];
        let flat = s[0] <= w + 1e-9 && s[1] <= h + 1e-9;
        let turn = s[1] <= w + 1e-9 && s[0] <= h + 1e-9;
        match (flat, turn) {
            (true, true) => Some(s[1] > s[0]),
            (true, false) => Some(false),
            (false, true) => Some(true),
            _ => None,
        }
    };
    order.sort_by(|&a, &b| {
        let da = lie(a).map_or(f64::MAX, |t| shape(a, t)[1]);
        let db = lie(b).map_or(f64::MAX, |t| shape(b, t)[1]);
        db.total_cmp(&da).then(a.cmp(&b))
    });
    let mut out: Vec<Option<Spot>> = vec![None; sizes.len()];
    // Open plates: (rows as (y, depth, x used)).
    let mut plates: Vec<Vec<(f64, f64, f64)>> = Vec::new();
    for &i in &order {
        let Some(turned) = lie(i) else {
            plates.push(Vec::new());
            out[i] = Some(Spot { item: i, plate: plates.len() - 1, x: GAP, y: GAP, turned: false, fits: false });
            // Nothing else goes on a plate a part overhangs.
            plates.last_mut().unwrap().push((0.0, f64::MAX, f64::MAX));
            continue;
        };
        let [sx, sy] = shape(i, turned);
        let mut placed = None;
        'plates: for (k, rows) in plates.iter_mut().enumerate() {
            // An open row with room across and depth enough.
            for row in rows.iter_mut() {
                if row.2 + sx <= w + 1e-9 && sy <= row.1 + 1e-9 {
                    placed = Some((k, GAP + row.2, GAP + row.0));
                    row.2 += sx + GAP;
                    break 'plates;
                }
            }
            // A new row on this plate.
            let used = rows.iter().map(|r| r.0 + r.1 + GAP).fold(0.0, f64::max);
            if used + sy <= h + 1e-9 {
                rows.push((used, sy, sx + GAP));
                placed = Some((k, GAP, GAP + used));
                break;
            }
        }
        let (plate, x, y) = placed.unwrap_or_else(|| {
            plates.push(vec![(0.0, sy, sx + GAP)]);
            (plates.len() - 1, GAP, GAP)
        });
        out[i] = Some(Spot { item: i, plate, x, y, turned, fits: true });
    }
    out.into_iter().map(|s| s.unwrap()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overlap(a: &Spot, sa: [f64; 2], b: &Spot, sb: [f64; 2]) -> bool {
        let (aw, ah) = if a.turned { (sa[1], sa[0]) } else { (sa[0], sa[1]) };
        let (bw, bh) = if b.turned { (sb[1], sb[0]) } else { (sb[0], sb[1]) };
        a.plate == b.plate && a.x < b.x + bw - 1e-9 && b.x < a.x + aw - 1e-9 && a.y < b.y + bh - 1e-9 && b.y < a.y + ah - 1e-9
    }

    #[test]
    fn packs_without_overlap_inside_the_bed() {
        // A fixed pseudo-random stream of footprints.
        let mut seed = 12345u64;
        let mut rnd = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f64) / ((1u64 << 31) as f64)
        };
        for round in 0..200 {
            let n = 1 + (rnd() * 12.0) as usize;
            let bed = [120.0 + rnd() * 200.0, 120.0 + rnd() * 200.0];
            let sizes: Vec<[f64; 2]> = (0..n).map(|_| [5.0 + rnd() * 150.0, 5.0 + rnd() * 150.0]).collect();
            let spots = pack(&sizes, bed);
            assert_eq!(spots.len(), n);
            for (i, s) in spots.iter().enumerate() {
                assert_eq!(s.item, i);
                let (w, h) = if s.turned { (sizes[i][1], sizes[i][0]) } else { (sizes[i][0], sizes[i][1]) };
                if s.fits {
                    assert!(s.x >= GAP - 1e-9 && s.y >= GAP - 1e-9 && s.x + w <= bed[0] - GAP + 1e-9 && s.y + h <= bed[1] - GAP + 1e-9, "round {round}: {s:?} {w}x{h} on {bed:?}");
                }
                for (j, t) in spots.iter().enumerate().skip(i + 1) {
                    assert!(!overlap(s, sizes[i], t, sizes[j]), "round {round}: {s:?} and {t:?}");
                }
            }
        }
    }

    #[test]
    fn small_parts_share_a_plate_and_big_ones_spill_over() {
        let spots = pack(&[[50.0, 50.0], [50.0, 50.0], [50.0, 50.0]], [220.0, 220.0]);
        assert!(spots.iter().all(|s| s.plate == 0));
        let spots = pack(&[[200.0, 200.0], [200.0, 200.0]], [220.0, 220.0]);
        assert_eq!(spots.iter().map(|s| s.plate).collect::<Vec<_>>(), vec![0, 1]);
        // Too long one way but fits turned.
        let spots = pack(&[[100.0, 240.0]], [256.0, 200.0]);
        assert!(spots[0].turned && spots[0].fits);
        let spots = pack(&[[400.0, 400.0]], [220.0, 220.0]);
        assert!(!spots[0].fits);
    }
}
