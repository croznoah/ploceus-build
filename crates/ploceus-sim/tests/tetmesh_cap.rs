//! The first-mesh cap of fine FEA (verifier of TODO limitation "fea-fillets"): the size field's
//! estimate of the element count misses a surface the mesher refined finely (an L bracket with
//! 0.8 mm rounds was estimated at 42k tetrahedra and meshed at 118k, whose solve then stopped
//! at the budget with a residual of 2.4 and was reported as an answer). `strict_cap` holds the
//! cap against the points actually placed.

use ploceus_sim::tetmesh::*;

/// A thin wide ring faceted finely: most of its box is empty, its wall is all near the facets.
fn fine_ring() -> (Vec<P3>, Vec<[u32; 3]>) {
    ring_sector_surface(30.0, 31.5, 0.0, std::f64::consts::TAU, 0.0, 6.0, 300)
}

/// A size field over the part's box with cells half the size, as FEA gives the mesher.
fn graded(v: &[P3], h: f64) -> SizeGrid {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in v {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let longest = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(hi[2] - lo[2]);
    SizeGrid::uniform(lo, hi, h, ((longest / (h * 0.5)).ceil() as usize).clamp(4, 96))
}

#[test]
fn the_cap_holds_against_the_points_placed_not_only_the_estimate() {
    let (v, t) = fine_ring();
    let size = graded(&v, 4.0);
    let vol = enclosed_volume(&v, &t);
    // the size field's estimate (about 3.3k) passes this; the mesh comes out about 16k
    let cap = 8_000;
    let loose = tetrahedralize(&v, &t, &size, &TetMeshOptions { max_tets: cap, ..Default::default() }).expect("meshes");
    assert!(loose.tets.len() > cap, "the estimate is not the count: {} tets", loose.tets.len());
    let strict = tetrahedralize(&v, &t, &size, &TetMeshOptions { max_tets: cap, strict_cap: true, ..Default::default() });
    match strict {
        Err(MeshError::TooManyElements { estimated, cap: c, .. }) => {
            assert_eq!(c, cap);
            // within a factor of the real count, not a guess off by the surface's refinement
            let real = loose.tets.len() as f64;
            assert!((estimated as f64) > 0.6 * real && (estimated as f64) < 1.5 * real, "estimated {estimated}, meshed {real}");
        }
        other => panic!("expected TooManyElements, got {:?}", other.map(|m| m.tets.len())),
    }
    // under a cap it fits, strict meshes as before
    let ok = tetrahedralize(&v, &t, &size, &TetMeshOptions { max_tets: 10 * loose.tets.len(), strict_cap: true, ..Default::default() }).expect("meshes");
    assert!(ok.stats.conforming && (ok.stats.volume - vol).abs() < 1e-7 * vol);
}
