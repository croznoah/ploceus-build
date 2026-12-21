# Ploceus FEA against an independent reference solver

This compares ploceus-sim's linear static FEA with a separate reference solver on five parts.
The test is `crates/ploceus-sim/tests/fea_reference.rs`, which runs in the workspace suite.
The reference data comes from `tools/fea_reference/reference.py --fine`, which writes the
`.surf` files under `crates/ploceus-sim/tests/reference/fea/`.

## The reference solver

This machine has no reference FEA package installed. CalculiX, Elmer, FreeFEM, scikit-fem,
sfepy and FEniCS are all absent, and scipy is missing too. So the reference is a solver written
from scratch in Python with numpy only. It shares no code with ploceus-sim:

- **Mesh:** structured hexahedral grids mapped to each part's shape: a box, an L, an O-grid
  round the hole, a cylindrical tube and a C-shaped hook. Each hex is split into six Kuhn
  tetrahedra, which are lifted to 10-node quadratic tets.
- **Solve:** 4-point Gauss stiffness, then Jacobi-preconditioned conjugate gradients down to a
  relative residual of 1e-10.
- **Loads:** consistent loads on the 6-node boundary triangles. Every node on a fixed face is
  held.
- **Probes:** displacement comes from T10 interpolation. Von Mises stress is the average over
  the elements that contain the probe point.

Each part is solved at two mesh levels (2 and 3). The change between the two levels is written
next to every probe as the reference's own discretisation error.

Two closed forms check the reference itself:

| check | reference | closed form | difference |
|---|---|---|---|
| cantilever tip deflection, Timoshenko (bracket) | -2.86838 mm | -2.922 mm | -1.84% (the fixed end is fully clamped; the beam formula lets the root warp) |
| cantilever bending stress at mid span | 8.341 MPa | 8.333 MPa | +0.09% |
| thick tube, outer radial displacement (Lamé) | 0.0126489 mm | 0.012681 mm | -0.25% |
| thick tube, bore von Mises (Lamé) | 3.6756 MPa | 3.6865 MPa | -0.29% |

## Ploceus's side

Ploceus reads each `.surf` file: the reference mesh's exact boundary surface, with every
triangle tagged as free, fixed, loaded or under pressure. It meshes that surface again with its
own tetrahedral mesher and solves with its own FEA. The settings are 12000 initial tets, up to
3 adaptive refinements and a 60 s budget. It then reads the same probes.

**Tolerance:** 3% for displacement and 6% for stress, plus twice the reference's own change
between mesh levels.

## Results

All five parts use E = 2300 MPa and ν = 0.35. Lengths are in mm, stresses in MPa.

| part | load | probe | ploceus | reference | error | tolerance |
|---|---|---|---|---|---|---|
| bracket 60x12x6 cantilever | 20 N at the tip | tip uz | -2.869938 | -2.868380 | -0.05% | 3.2% |
| | | mid-span top von Mises | 8.334745 | 8.340950 | -0.07% | 6.2% |
| | | quarter-span bottom von Mises | 12.466686 | 12.459500 | +0.06% | 6.1% |
| L-bracket 40x40, 6 thick, 15 wide | 15 N down on the foot, upright end fixed | foot end uz | -1.551125 | -1.546430 | -0.30% | 3.5% |
| | | foot end ux | -0.599840 | -0.599289 | -0.09% | 3.2% |
| | | upright back von Mises | 5.941238 | 5.941860 | -0.01% | 6.0% |
| | | foot top von Mises | 2.815927 | 2.822430 | -0.23% | 6.1% |
| plate 80x40x4, 12 mm hole | 400 N tension | end ux | 0.097084 | 0.097007 | +0.08% | 3.2% |
| | | hole edge von Mises (concentration) | 8.380930 | 8.534510 | -1.80% | 9.8% |
| | | far field von Mises | 2.157909 | 2.150130 | +0.36% | 6.2% |
| | | beside the hole von Mises | 2.925832 | 2.923780 | +0.07% | 7.1% |
| tube r10/14, 60 long | 1 MPa inside, one end fixed | outer radial displacement | 0.012628 | 0.012649 | -0.17% | 3.0% |
| | | bore von Mises | 3.654592 | 3.675630 | -0.57% | 7.3% |
| | | outer von Mises | 2.073709 | 2.084950 | -0.54% | 7.1% |
| hook, half ring r15/23, 8 thick | 10 N on the free end | tip uy | -0.140579 | -0.140571 | -0.01% | 3.1% |
| | | tip ux | -0.172021 | -0.172007 | -0.01% | 3.0% |
| | | inner fibre von Mises | 2.778448 | 2.779830 | -0.05% | 7.8% |
| | | outer fibre von Mises | 1.776418 | 1.793680 | -0.96% | 6.5% |

The largest error is at the stress concentration at the hole's edge, -1.8%. Even there, the
reference itself still moved 1.9% between its two mesh levels.

Ploceus's solve times in the release build, one test at a time:

| part | time |
|---|---|
| bracket | 7 to 16 s |
| L-bracket | about 50 s (3 refinements) |
| plate | 14 s |
| tube | 44 s |
| hook | 14 s |

These runs ask for refined meshes on purpose. They are not the 2 s default tier used for
checks.

## Reproducing

```
python3 tools/fea_reference/reference.py --fine
cargo test --release -p ploceus-sim fea_reference:: -- --nocapture
```

`--fine` uses mesh levels 2 and 3 and takes about 24 minutes. Leaving it out uses levels 1
and 2, which is quicker but makes the recorded tolerances wider.
