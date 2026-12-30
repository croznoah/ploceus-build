# Where the tolerance numbers are from

What `tolerance`, `datum` and `finish` lines are read against, in `crates/ploceus-checks/src/precision/`. The ISO standards are sold,
so their tables were read from public copies, not at first hand.

## Fits (`H7`, `k6`)
| What | From |
|---|---|
| Grades IT5 to IT13 | https://en.wikipedia.org/wiki/IT_Grade ; https://www.roymech.co.uk/Useful_Tables/ISO_Tolerances/ISO_Tol_T.htm |
| Where a shaft's letter starts | https://www.roymech.co.uk/Useful_Tables/ISO_Tolerances/ISO_SHAFT_LIM_1.html |
| Limits printed out, to check against | https://www.roymech.co.uk/Useful_Tables/ISO_Tolerances/ISO_286_2s.html and `ISO_286_2H.html` beside it |

- Holes K, M, N and P are worked out from the shaft of the same letter by the standard's delta rule. A script checked them: K7,
  M7, N7, P7 and k6, n6, p6 come out as printed from 3 to 400 mm.
- From general knowledge, not a page: M6 from 250 to 315 mm starts at -9 µm, and delta is 0 up to 3 mm.
- Not found, so refused with a message: over 500 mm, `k` over grade 7, `N9`.

## Sizes with no tolerance (`general medium`)
ISO 2768-1:1989, classes f, m, c and v: https://www.wevolver.com/article/iso-2768-general-tolerances-tables-classes-current-status and
https://amesweb.info/fits-tolerances/iso-2768-linear-dimensions-tolerances.aspx agree.

- The drawing prints the year. A new edition is on its way and its tables were not seen.
- ISO 2768-2 (classes H, K, L, for shape) is withdrawn, replaced by ISO 22081:2021, so it is not offered.

## What each way of making holds (W0773, W0646)
| Made | Holds, at its best | From |
|---|---|---|
| Machined, a size | grade 6 | finish milling and fine boring: https://kesugroup.com/?p=4406 ; Protolabs gives ±0.127 as standard and ±0.0127 at best |
| Machined, a shape | 0.01 mm | https://www.hubs.com/cnc-machining/ |
| Machined, finish | Ra 0.4 | the same: 3.2, 1.6, 0.8 and 0.4 offered |
| Sheet, cut | ±0.13 mm to 305 mm, ±0.25 over; ±0.38 across a bend | https://sendcutsend.com |
| Moulded | ±(0.08 + 0.002 for each mm); flat to 0.4, or 0.8 past 100 mm | https://www.protolabs.com/services/injection-molding ; https://www.hubs.com/injection-molding/tolerances-dimensional-accuracy |
| Die cast | 0.3 % of the length | https://www.xometry.com die casting |
| Sand cast | taken as ISO 2768 coarse | **not found**: an assumption |
| Printed | this printer's own, as `stackup` has it | Ploceus's printer model; Hubs and Formlabs give ±0.5 %, 0.5 mm at least |

## How datums and shapes go together
https://en.wikipedia.org/wiki/Geometric_dimensioning_and_tolerancing for which kinds need a datum. That run-out and coaxiality are
measured round a middle line is general knowledge.

Left out: symmetry, and most-material conditions (the circled M).
