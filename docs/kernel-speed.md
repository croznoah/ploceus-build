# Kernel speed experiments · 22 December 2026

Baseline is d74f71d, release Rust 1.100.1 on an Intel Core Ultra 7 258V (4 performance and
4 efficiency cores). The goal is a threefold reduction in time to evaluate a design, both
from scratch and after changing one number on one line. This includes the checks and
simulation that run during evaluation. Cargo compilation is outside these timings.

The median held-out design ran **1.235× faster cold** and **1.256× faster after a
one-line edit**. The sums improved 1.110× and 1.108×. The 3× goal remains open.
[Results and limits](#final-holdout-results) · [Per-design measurements](kernel-speed.tsv)
· [Comparison script](../scripts/compare-edits)

A later round the same day, from 005a81d with a 2× goal, is [at the end](#a-further-round-from-005a81d).
Cold builds ran 1.21× faster on the development set and 1.15× on 40 new designs written
for it; first edits 1.16× and 1.18×. The 2× goal remains open there too.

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

## A further round from 005a81d

Same machine and toolchain, baseline 005a81d, goal 2× cold and after a one-line edit.
Every change kept leaves every output as it was: the work is shared out or reordered,
never approximated. [Per-design measurements](kernel-speed-2x.tsv).

| Set | Files | Cold, ms | Ratio of sums | Median | First edit, ms | Ratio of sums | Median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Development, tuned on | 51 | 2,218.4 → 1,839.4 | 1.206× | 1.149× | 1,931.6 → 1,663.5 | 1.161× | 1.150× |
| New designs, opened after the freeze | 40 | 10,647.3 → 9,298.0 | 1.145× | 1.125× | 7,947.1 → 6,729.9 | 1.181× | 1.126× |
| Previous holdout, not tuned on here | 159 | 7,948.6 → 7,054.6 | 1.127× | 1.136× | 6,508.3 → 5,822.2 | 1.118× | 1.130× |

Each design in its own process, eight threads, FEA disk reuse off, medians of nine runs
(three for the previous holdout, with scripts/compare-edits). Counting a change under 2%
as a tie, cold builds were faster / tied / slower on 46 / 2 / 3 development designs,
38 / 2 / 0 new ones and 132 / 10 / 17 of the previous holdout. The five largest cold
losses there were retimed with eleven runs: none was slower. No development or new
design reached 2× cold; one of the previous holdout did (vase_label, 213 → 101 ms). One
development edit did (mechanisms, 109 → 48 ms).

The 40 new designs were written for this test by a separate agent that saw none of the
changes: brackets, enclosures, mechanisms, shelled and swept shapes, 5 ms to 1.5 s each.
They were built and timed once, after the code was frozen. They live outside the
repository (.scratch/speed2x/unseen), so their rows in the table file name them only.

### What was kept

- `robust::incircle`, the mesher's most-called exact predicate, answers its
  near-degenerate cases by exact integer arithmetic before the adaptive expansions
  (vendor/robust, a fork of 1.2.0 patched in from Cargo.toml; its tests run with the
  workspace's). Same sign always. 1.08× cold on one thread, about 1.03× on eight.
- The phases after the build (validation, overlaps, physics, gaps and the rest) are offered
  to idle threads as soon as the last part exists, while the explicit checks are still
  being answered (`ahead::Phases::early`). Development cold sum 2,161 → 2,089 ms.
- Shared out, with results put together in the original order: the node values of a spline
  face's integrals (lantern 119 → 91 ms), the face data of both bodies of a boolean, its
  search for edges lying in faces, the four loops of a deformation (bent_strap 151 → 115),
  the bounds of bulging faces, the layers of the sampled overlap between meshed gears
  (mechanisms 146 → 112 cold, 103 → 50 after an edit), the rows of the dense factorisation
  at the stress solver's coarsest level.
- Each heat case's solve is started on a thread of its own before the checks that read it.
  Before, every thread could be waiting for two solves while the third had not begun
  (vented_enclosure 152 → 133 cold, 137 → 113 after an edit).
- The lists of a boolean's result are reserved at their final length.
- `[profile.release] codegen-units = 1`: 1.025× cold and 1.036× on edits; compiling the
  workspace from scratch takes 66 s instead of 34. `iter` is unchanged.

### What was dropped

- Fat LTO on top of one unit a crate: a further 1.019× cold and 1.005× on edits, for
  36 s more at every link.
- jemalloc preloaded: 1.031× cold by sum, 0.991× on edits (the stress solve 46 ms slower).
- glibc's allocator told to keep large blocks (mmap and trim thresholds raised):
  1.023× cold and 0.995× on edits on the ten heaviest development designs.
- Not attempted, each under 1% of wall time by the sampler: the projections inside
  `split_edges`, building a ray tree's halves side by side, running a boolean's final
  check beside its zero-thickness search.

### Output parity

- 1,493 designs (the corpus and the agent-evaluation designs), each with one edit and its STL
  export: 2,957 builds, 5,334 bodies, 1,855 STL files. The run flagged 17 designs. Each
  was then built four times with each binary, alone on a quiet machine. Eleven agreed
  every time: they had been flagged for a character count in the summary line that moves
  with the elapsed-time text, or for a result that changed under load. Six give different
  report digests from one run to the next with the baseline binary alone (three copies of
  a Geneva drive, two pill boxes, one corpus attempt); their bodies agree in every run of
  both binaries. No difference traced to the changes.
- Development: 190 builds, 356 bodies, 79 STL files, none differ. New designs: 157 builds,
  334 bodies, 72 STL files, none differ.
- One, three and eight threads give the same snapshots on the development set.
- `edits --verify` with four edits a design: every rebuild equals a cold build of the
  edited file.
- scripts/check full: 1,553 passed, none failed, 21 ignored, eight crates. Its first run
  failed one test, `a_slowdown_past_the_limit_fails`, which halves a design's budget and
  expects the build to look too slow: at 0.59 of a budget recorded three rounds ago it no
  longer did. The budgets were re-recorded (`ploceus bench --update`).

### Where the time floor is

Development set, final build, sums in ms:

| Threads | 1 | 2 | 3 | 4 | 6 | 8 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Cold | 4,408.8 | 2,951.7 | 2,326.1 | 2,095.4 | 1,883.7 | 1,825.7 |
| First edit | 2,821.6 | 2,196.0 | 1,843.9 | 1,720.4 | 1,653.3 | 1,661.5 |

Three bounds follow, from the loosest to the one that binds.

- **The same work in any order.** The machine does at most eight threads' worth at once
  (measured: eight single-threaded builds side by side run at 6.0 to 6.8 times the rate
  of one alone, the efficiency cores being slower). One thread's worth of work divided by
  eight is 551 ms cold and 353 ms for edits. No schedule of the same work can beat that,
  and it is below the 2× targets (1,109 and 966 ms), so the amount of work is not what
  stops 2×.
- **What does not shrink with threads.** Fitting T(n) = S + P/n to one to four threads
  gives S = 1,334 ms cold and 1,385 ms for edits (1,384 and 1,428 fitting all six
  points). That is 1.20 and 1.43 times the 2× targets: with any number of cores the
  pipeline as it stands ends at about 1.66× cold and 1.40× for edits over the baseline.
- **What runs alone.** A sampler that reads every thread's stack twice a millisecond finds
  at most one thread working for 45.6% of a cold build's wall time and 52.8% of an edit's
  (839 and 878 ms). Keeping that and packing everything else perfectly onto eight
  threads gives 1,380 ms cold and 1,243 ms for edits, in line with the fit.

The time with one thread working is, by share of wall time: cold, booleans 12.1%, other
feature work 4.5, rigid-body dynamics 4.1, release 3.5, blends 2.6, water 2.6, mass 2.5,
airflow 2.5, meshing 1.7, printing 1.5; edits, one stress solve (optimize_hook) 14.2,
booleans 7.7, release 4.9, airflow 3.6, other feature work 3.5, water 2.5. A feature
needs the body the feature before it left, a solver step the step before. Inside the
boolean what still runs alone is spread over pieces of 2% or less each.

A one-line edit must redo the edited feature and every later feature of its part, the
faces whose content changed, and the checks and simulations that read a changed part.
What it skips is mostly work that ran in parallel anyway (unchanged faces' meshes and
integrals): on one thread a first-line edit costs 0.64 of a cold build, on eight 0.90.
With four edits spread through each file the mean rebuild is 0.67 of cold in one process.

So 2× was not reached, and on this machine it is out of reach of scheduling: the part
of the pipeline that waits on its own earlier results is longer than the whole 2×
budget. Getting there needs less work on that path, which means different algorithms:
booleans that touch only the faces near the tool, cheaper solvers, or reuse finer than
a feature on edits. Each of those can change outputs. As before, nothing here proves
what a different algorithm could not do.

