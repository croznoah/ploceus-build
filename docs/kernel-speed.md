# Kernel speed experiments · 22 December 2026

Baseline is d74f71d, release Rust 1.100.1 on an Intel Core Ultra 7 258V (4 performance and
4 efficiency cores). The goal is a threefold reduction in time to evaluate a design, both
from scratch and after changing one number on one line. This includes the checks and
simulation that run during evaluation. Cargo compilation is outside these timings.

The median held-out design ran **1.235× faster cold** and **1.256× faster after a
one-line edit**. The sums improved 1.110× and 1.108×. The 3× goal remains open.
[Results and limits](#final-holdout-results) · [Per-design measurements](kernel-speed.tsv)
· [Comparison script](../scripts/compare-edits)

## Protocol fixed before tuning

- Tune on the 51 paths in crates/ploceus-cli/bench/budget.tsv. Use the edits example
  with three edits per design, also sampling individual call stacks. Report cold and
  mean edit time separately. A change to a dimension can make a design invalid. Include
  these results and check that the diagnostic agrees.
- Reserve the valid corpus/new and agent-eval/refs2 designs and every tenth valid
  corpus/runs path in manifest order (starting at the first) for the final comparison.
  Give each design its own process to avoid borrowing cached geometry from another file.
- Compare full precision mass properties, topology and digests, including the edits.
  Run the release tests. Keep the same precision, checks, time limits and meshes.
- Test the limits of the actual pipeline. A profile can bound the benefit of eliminating
  a particular phase. It cannot prove an absolute lower bound for all possible algorithms.

## Initial measurements

The first multi-thread pass in one process took 2,478 ms cold and 1,691 ms for the sum
of per-design mean rebuilds (edits --phases, PLOCEUS_TIMES=1, editable files only).
Parts and explicit checks accounted for 1,237 / 757 ms. Validation, physics and use
notes accounted for another 783 / 567 ms. Those phase times include waiting and overlap
with speculative work. Even eliminating all feature time leaves over half the edit cost.

A separate single-thread SIGPROF sample across the same cold builds and edits found
~20% in tessellation, ~20% in boolean Fuse::run, and ~12% in physics::run. These
inclusive percentages can overlap. No single hot function accounts for the target.
On eight threads ~33% of stacks included the speculative late phase worker. Test the
cost of copying its inputs and the repeated work before tuning individual solvers.

## Sharing and flooding

Iter profile (for fast A/B exploration only), one process, three edits, eight threads.
After discarding a run overlapping rustc, a baseline took 2,872 / 1,924 ms. Copy-on-write
arenas took 2,732 / 1,826 and 2,751 / 1,827 ms. A worker or an undo point can hold a whole
body without copying the surface, vertex, edge, coedge, loop, face and shell vectors.
Writing still invalidates that arena's derived data and detaches the vector.

The rinse check used to allocate multiple vectors per grid column and binary-search the
column boundaries for every heap pop. Keep the common two hits inline and use one contiguous
array with a reverse index. Same crossing, ordering, flood priority, clearance and volume
rules. With both changes, 2,571 / 1,728 ms against a fresh baseline of 2,875 / 1,945 ms.

The source has a surprise relative to the earlier commit description. The late phase
offer starts after run_unit returns. A finished part can wait behind an unrelated long
feature before any worker starts its validation.

## Scheduling and arithmetic experiments

- Rejected a pipeline that offered validation, rinse and thin walls to idle threads at
  each part's completion. Two runs at 2,531 / 1,715 and 2,641 / 1,737 ms bracketed
  2,577 / 1,721 without it, with more CPU and memory. Most example files have one
  expensive part. A maximum of four threads instead of eight cost 9% cold and 4%
  on edits in a separate two-edit run (one thread cost 114% and 75% more).
- Fused spline second derivatives on polynomial patches, preserving row summation order
  and keeping the original Newton solver. Single-thread subset (bent_strap, vessel,
  lantern, kitten, terrace) 1,275–1,314 / 893–919 vs 1,316–1,321 / 914–915 ms.
  Dropped the extra implementation for this small, inconsistent gain.

## Follow-up experiments

- A flat flood frontier represented by a three-level bit set preserves the maximum
  node ID tie break. Other levels use a heap, including lower ones reached via a ceiling.
  2,489–2,562 / 1,702–1,716 vs 2,620 / 1,737 ms. This matters most on small parts.
- Cylinder triangulations can be shared across placements when only UV data was read.
  Any world-space test or generated interior vertex disqualifies that entry. Combined
  with smaller parallel mesh batches and moving copies outside the global mesh lock,
  2,519–2,547 / 1,664–1,675 vs 2,552 / 1,703 ms. Modest overall.
- On the early version with shared bodies and the contiguous flood, target-cpu=native
  took 2,314 / 1,582 ms in release. Unmodified portable baseline alongside 2,392 / 1,652.
  This did not justify making the binary machine-specific.
- A main-thread wall sampler found 41% waiting on condition variables, including workers
  running whole parts and thermal solves. Trimmed speculative phase work, parallelised
  independent offsets, edge fits, projections and spline sign grids. Individual parameter
  traces remain sequential. The shell subset showed faster edits (333–336 vs 353–355 ms)
  but cold results overlapped. The extra spatial bound and sampling changes on vessel,
  lantern, knob and bent strap took 654 / 384–395 vs 661–690 / 399–407 ms.
- Changed voxel morphology to merge whole contiguous slices. In a first experiment a
  shift of 2w+1 could miss a clipped edge, so restricted it to w+1. Scheduled thermal
  cases independently. Vented enclosure, six edits, mean 134 vs 158–172 ms, same digests.

## Geometry fingerprints and the quality gate

- The last two tuning builds took 2,413 / 1,583 vs 2,325–2,370 / 1,541–1,571 ms
  in the iter profile. The latter reuses a whole-body hash prefix until any one of
  six geometry lists is written, and builds the branches of large ray trees in parallel
  before joining them in the original order. Changes by this stage were worth a few
  percent each. Freeze performance tuning here and open the holdout.
- First pass, all 190 development and 622 held-out builds agreed on serialized bodies,
  topology and mass properties. Two report mismatches among the 159 held-out designs
  were isolated to hook_wall and shelf_bracket, both using FEA. The solver reports
  elapsed time on the first solve and a cache hit on reuse. Both binaries had used the
  same disk cache. Repeating hook_wall 25 times per binary gave identical reports.
  Updated the comparison to disable disk reuse for timings and use independent empty
  directories for output comparisons. Compare the solver records themselves excluding
  run time, then compare reports with each binary using its own records.
- The full test suite caught a debug output change. The cached hash exposed
  process-specific stamps in Body's Debug representation. Restored the original
  formatting and bypassed hash reuse during explicitly cold checks. All eight
  speed_paths tests passed, including exact mesh comparisons after booleans,
  translation and mutation of shared bodies.

## Reproducing the measurement

Build the same edits example with both revisions using the same Rust toolchain and
release profile. Copy the current crates/ploceus-eval/examples/edits.rs to a separate
checkout of d74f71d for the baseline. The extra switches affect measurement only.
Run from the candidate repository root with OLD and NEW set to the two executable paths.

```sh
cargo build --release -p ploceus-eval --example edits
scripts/compare-edits "$OLD" "$NEW" --snapshot --runs 0
scripts/compare-edits "$OLD" "$NEW" --snapshot --runs 0 --holdout
scripts/compare-edits "$OLD" "$NEW" --per 1 --runs 3
scripts/compare-edits "$OLD" "$NEW" --per 1 --runs 3 --holdout
scripts/compare-edits "$OLD" "$NEW" --per 1 --runs 1 --bounds
scripts/compare-edits "$OLD" "$NEW" --per 1 --runs 1 --bounds --holdout
scripts/check full
```

The final timing uses just the first eligible line so the edit immediately follows the
original. The harness increases the last eligible numeric literal by 2%. Multi-edit
exploration and output checks instead sample up to three different lines relative to
the original. Each cold measurement starts a fresh process with FEA disk reuse off.
The timer covers evaluate_in, including parsing, included files, kernel work,
validation and simulations. It excludes process startup, reading the root source,
formatting and exporting. This is application-cold with normal OS file caching.
Alternate binary order. Sum per-design medians across three trials. The typical
speedup is the median of individual design ratios. Report every design, including
slowdowns and unsuccessful edits. Designs without an eligible edit count only for cold.

## What the timing bound means

Let T be elapsed evaluation time, A the wall time in parts and explicit checks, and
B = T − A everything else. For fixed stage durations, even starting both at once with
no resource conflicts takes at least max(A, B). This deliberately gives permission
to violate real dependencies. The bound is sharp for that relaxed two-stage model.
Apply it per file before adding. The benchmark subtracts rounding uncertainty,
allowing ±0.05 ms on T, ±0.5 ms on A, and up to 1 ms for an omitted phase. For
concurrent variants the phase timer sums overlapping calls, so use just T/2 there.
Collect these traces separately, since instrumentation itself costs time.

This is a limit on overlap alone. Changing the algorithms, eliminating inputs to
a computation or reusing work could shorten either stage. Neither these traces
nor any finite benchmark establishes an absolute floor across all implementations.

## Export comparison

Compared release CLI builds of the 51 development and 159 reserved originals in
separate processes, each with its own empty STL output directory, history off,
PLOCEUS_NO_CACHE=1 and PLOCEUS_FIX_BUDGET_MS=0. Exit status and the mapping from
relative file name to SHA-256 of every STL agreed for all 210 paths. This covered
79 development and 202 held-out STL files. Both builds withheld key_hook_rack,
whose pegs are disconnected. A separate export with --allow-invalid on both sides
also matched for this part. No production validation flag was changed.

## Release gate and development timing

The final scripts/check full run passed all 1,544 active tests across seven crates,
including the CLI budget test. Zero failed or timed out. 21 ignored tests were
not run. The isolated snapshot comparison found no differences on 190 development
builds, 356 bodies and one independently solved FEA record.

The 51-design timing totals fell from 2,712.9 to 2,332.7 ms cold (1.163×) and from
2,329.7 to 1,963.4 ms for 50 first edits (1.187×). Median design ratios were
1.263× and 1.331× respectively. Cold timings improved for 49, regressed for one
and tied for one. Edits improved for 45, regressed for four and tied for one.
The largest edit saving was 67 ms on vented_enclosure. The largest regression was
13.6 ms on mechanisms. A single edit to optimize_hook spent 450.5 ms overall
with disk reuse disabled, compared with 460.8 ms before. Expensive fresh solves
carry far more weight in the sum than in the median.

## Final holdout results

These designs were held back from performance tuning. Some come from related
families in the corpus. This measures generalization to new files on this machine,
with no claim about all CAD workloads. See [the per-design data](kernel-speed.tsv).
The first four numeric columns contain the medians. The trace columns come from
the separate, instrumented run. NA cells mean there was no eligible line.

| Holdout | Files | Baseline ms | Optimized ms | Ratio of sums | Median ratio | Faster / tied / slower |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold | 159 | 8,914.8 | 8,031.5 | 1.110× | 1.235× | 149 / 0 / 10 |
| First edit | 158 | 7,353.9 | 6,636.3 | 1.108× | 1.256× | 147 / 1 / 10 |

The largest cold gain was 39.4 ms on refs2/junk and the largest loss 6.5 ms on
nb19/n-charge-dock. The largest edit gain was 53.3 ms on nb23/n-vibe-lamp and
the largest loss 5.0 ms on hb3-opus/h-rpi. Three trials help with scheduling noise,
but small changes can still be noise. Two short edits reached 3× at the timer's
resolution, battery_holder and cable_comb. No cold design did.

| Instrumented trace | Baseline ms | Optimized ms | Perfect overlap lower bound, ms | 3× target, ms |
| --- | ---: | ---: | ---: | ---: |
| Development cold | 2,568.6 | 2,318.1 | 1,629.5 | 856.2 |
| Development edit | 2,216.5 | 2,018.0 | 1,589.5 | 738.8 |
| Holdout cold | 9,118.9 | 8,185.8 | 6,505.6 | 3,039.6 |
| Holdout edit | 7,313.2 | 6,693.0 | 5,392.9 | 2,437.7 |

Even the three largest edit bounds alone sum to 2,450.0 ms. They are shelf_bracket
(1,113.75), diamond_knurl_knob (843.50) and hook_wall (492.75). The six largest cold
bounds alone sum to 3,274.85 ms. Thus, **even giving every other design zero cost**
and overlapping those two stages perfectly still misses 3× for both traces.
The same concentration shows up without instrumentation. The three largest edit
medians sum to 2,512.4 ms, above the entire 2,451.3 ms target. The next major
speedups would have to cut work inside expensive stages, including fresh finite
element solves and dense patterned geometry. These measurements do not establish
that 3× is impossible with new algorithms.

## Final output parity

The first independent cold FEA comparison overlapped the workspace tests. The
baseline saved three records for shelf_bracket and the candidate four. The report
on its line 2 edit differed. A repeat of the entire holdout on an otherwise idle
machine using fresh separate caches gave **zero differences** on all 622 builds,
965 bodies and eight FEA results. The existing wall-clock solver allowance can
affect completion under load. All comparisons used the original allowance.
Together with the development set, this covers 812 builds including 602 edits,
1,321 body snapshots and nine fresh FEA records. Snapshots check hashes of the
serialized geometry and report plus full precision mass properties and topology.
These checks cover the sampled inputs. Other designs can still expose regressions.

The last run kept all 210 designs in one process with the existing --verify mode.
Each of the 602 modified inputs was rebuilt independently with the evaluator and
kernel caches bypassed. Zero report digests differed. This check retained the
normal FEA disk cache. Fresh FEA solves were checked separately above.
