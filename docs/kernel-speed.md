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

A round on the [motion and simulation engines alone](#the-motion-and-simulation-engines-from-bc548f5),
from bc548f5 with a 10× goal, made them 3.7× faster cold and 3.4× after an edit on new
designs. The 10× goal is open, and out of reach on this machine for the reasons given there.

A round on the [newer checks and language](#the-newer-checks-and-language-from-198cc92c), from
198cc92c with a 10× goal: about 2× on whole builds of unseen designs in the app, 1.3 to 1.9× on
whole `ploceus build` commands, 3 to 5× on drawings, and why 10× is out of reach of this
kernel's methods.

## Protocol fixed before tuning

- Tune on the 51 paths in crates/ploceus-cli/bench/budget.tsv (since removed). Use the edits example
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

## The motion and simulation engines, from bc548f5

23 December 2026, same machine, goal 10× for motion and simulation: joints, closed loops,
gears, locked parts, settling and dropped parts, stress, buckling, heat, airflow and
water. Times are the milliseconds those engines take, not the whole build, which also
makes the geometry. Compiling the kernel is not timed here. Eight threads, one design at
a time, nothing reused from disk. "Edit" is the rebuild after changing one number on one line.
[Per-design measurements](kernel-speed-motion.tsv).

| Set | Designs | Cold, ms | Ratio of sums | Median | Edit, ms | Ratio of sums | Median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Development, tuned on | 44 | 21,926 → 4,945 | 4.43× | 2.15× | 18,557 → 4,101 | 4.52× | 2.13× |
| New designs, first set | 30 | 30,606 → 7,658 | 4.00× | 2.46× | 24,544 → 5,734 | 4.28× | 2.54× |
| New designs, second set | 20 | 15,214 → 4,086 | 3.72× | 2.94× | 11,814 → 3,487 | 3.39× | 2.65× |
| Repository designs not used before | 110 | 48,646 → 16,113 | 3.02× | 1.82× | 43,562 → 16,861 | 2.58× | 1.82× |
| Corpus | 173 | 112,881 → 17,931 | 6.30× | 2.92× | 69,503 → 10,870 | 6.39× | 2.52× |

Medians leave out designs under 20 ms. One run each, and the median of three for the
second new set. The **second new set is the test**: written by a separate agent that saw
neither the changes nor the first set, and timed once the code was frozen, when it gave
3.7× cold and 3.4× after an edit, with no design slower. The first new set found faults
when it was opened (2.8× and 3.1× then) that were fixed, so its figures here are not a
test of anything. Comparing reports on the second set
and the repository designs led to more fixes, one of which spares a design that runs out of
time from trying again; the figures above are from after those, and the totals hardly moved.
The corpus baseline was timed earlier the same day.

Six designs of the 377 reach 10× cold; the sums do not. Whole builds of the 110 repository
designs, geometry included, went from 113.8 to 81.1 s. Designs outside the repository are
only named in the table.

### What was kept

Strength (FEA):

- The equations are kept by blocks of nodes, the upper half in double precision and the
  smoother's copy in 16-bit numbers, and solved by conjugate gradients with one multigrid
  cycle on the quadratic mesh, its corners, then smoothed aggregation
  (`ploceus-sim/src/multigrid.rs`). Reading the matrix from memory was the cost; this reads
  far less. The residual, the tolerance and the answer stay in double precision.
- The mesher's exact predicates decide nearly every close call with two-double arithmetic
  before the full expansions, edge and face improvement look again only where something
  changed, and independent parts of it run side by side with the results put together in
  the original order.
- Load cases of one part share its mesh and equations. Checks waiting for loads are worked
  out ahead, longest first, and two threads never solve the same thing twice.
- A loaded piece that nothing holds is refused at once; before, the solver looked for an
  answer that does not exist until its time was up. What ran out of time is remembered for
  the rest of the build (by part and time allowed), not tried again for each check.
- Buckling: one line recomputed the whole vector's norm for every entry of it. Hoisting it
  took the bench leg test from 7.2 s to 0.7 s, together with the solver.

Motion:

- `swept.rs` looks at a joint's whole range at once. Turning keeps every point's distance
  from the axis and sliding sweeps a box, so most pairs of parts are cleared for all steps
  in one look.
- A part and what it carries are swept part by part; the slow joined solid is made only
  where two pairs overlap at once. A pair that meets the same way at every step is cut once.
- Closed loops and gear trains: a moved link touches only its own equations, and the least
  squares works on all columns side by side. Same numbers to the last bit.
- Locked-parts checks try ways out side by side; settling and dropped parts look up contacts
  in batches; mesh distances skip points that cannot have come near since the last look.

Heat, air and water: one preconditioner for all passes of a solve, pocket and region
searches by runs of cells instead of cell by cell, and a closed form for the flow through
an opening.

### What was dropped

- Exact solves on clusters of flat elements, an exact solve on the corner mesh, and a direct
  factorisation of the whole system: each cost more than the iterations it saved.
- Starting a load case from another's answer: no fewer iterations worth having.
- A looser solver tolerance: faster, but it moves the results.
- Inserting mesh points side by side on speculation: too many had to be taken back.

### Output parity

- 1,140 builds of the sets above and 53 designs with much motion, old engine against new,
  at full precision: every body the same, stress results within 3 parts in 10⁹ (the solver
  stops at another step of the same tolerance). The reports of nine designs differ:
  - five name another of several exactly equal answers: the place of an overlap that is the
    same all the way round, one of two mirrored hottest points, the order of equal parts;
  - two have a loaded piece that nothing holds: both engines refuse, the new one at once;
  - one runs out of time in both engines and is refused by both;
  - one had a false warning with a number of 300 digits (loads that cancel out were compared
    with their sum, zero), different in its last digits. Fixed since, on its own.
- On a crowded machine a suggested fix can lose a part's name (its trial builds have a limit in
  real time), equally often with the old engine and the new: 5 runs in 30.
- One, three and eight threads give the same 1,098 snapshots.
- Rebuilds against cold builds of the edited file: 45 edits are flagged, the same 45 with
  the old engine.
- scripts/check full: 1,644 passed, none failed, 22 ignored.

### The floor for these engines

Engine milliseconds, final build:

| Threads | 1 | 2 | 4 | 8 | 10× needs |
| --- | ---: | ---: | ---: | ---: | ---: |
| Development, cold | 19,544 | 9,832 | 6,684 | 5,026 | 2,193 |
| Development, edit | 14,377 | 7,630 | 5,111 | 4,105 | 1,856 |
| Second new set, cold | 12,071 | 7,157 | 4,958 | 4,086 | 1,521 |
| Second new set, edit | 9,660 | 5,869 | 4,126 | 3,487 | 1,181 |

- **The same work, perfectly shared.** Independent copies of this work, sharing nothing, run
  on the eight cores at no more than 6.7 times the rate of one (four cores are slow, and all
  share one memory). One thread's time over 6.7 is a floor for any schedule of today's work:
  2,917 ms cold and 2,146 for edits on the development set, 1,802 and 1,442 on the new one.
  That is 7.5×, 8.6×, 8.4× and 8.2× over the baseline. **10× is not reachable here by any
  scheduling**, only by doing less work.
- **What does not shrink with threads.** Fitting T(n) = S + P/n gives S = 2,445 ms cold and
  2,226 for edits on the development set, 2,740 and 2,432 on the new one. With any number
  of cores the pipeline as it stands ends near 9.0× and 8.3×, and 5.6× and 4.9×.
- **What is left in the big pieces.** The stress solver waits for memory: at the machine's
  bandwidth the matrix cannot be read more than 2.4 times faster than it is. Putting points
  into the tetrahedral mesh is one after another, each needing the mesh the one before it
  left, an eighth of the time. In motion the floor is one exact boolean where two parts
  really do meet, which belongs to the geometry core and was left alone.

After a one-line edit the same bounds hold for what the edit reaches. An edit to a part
that is loaded or moves changes its mesh, so its equations or its sweep are new; what an
edit does not reach is already reused.

This is a floor for this pipeline on this machine. It does not prove that no other method
could do better: a coarser stress mesh or a looser tolerance would be faster, but would
change the answers.

## The newer checks and language, from 198cc92c

24 December 2026, Apple M1 (4 performance and 4 efficiency cores, 16 GB), Rust 1.100.1, goal
10× for what CHECKS_LOG.md and LANGUAGE_LOG.md list: natural frequency, shaking, heat over time
and heat stress, parts solved together, welds, flexing, buckling, infill, spare material, making
checks, tolerances, drawings, flat patterns, and the newer language. Times are of the whole
build (text to answers) and of the drawings after it, one design at a time, nothing reused from
disk. "Edit" is the rebuild after changing one number on one line. Compiling the kernel is not
timed. [Per-design measurements](kernel-speed-checks.tsv).

Three sets: 35 development designs, tuned on; 36 unseen ones (24 of them complex: 60 lines or
more), some of which were opened late in the round to find faults; and 16 complex ones written
after that by an agent not told what had changed, not opened before they were first timed (2.12×
cold, 1.32× as commands). Nothing was tuned on those; one last fix, to slowdowns seen on the first
two sets, was checked on them too. Sums of the final build, with the geometric mean of each
design's own gain in brackets:

| | development, 35 | unseen, 36 | unseen and complex, 16 |
|---|---:|---:|---:|
| Whole build, cold | 42.1 → 15.8 s, 2.66× (1.90×) | 107.8 → 51.9 s, 2.08× (1.98×) | 40.1 → 18.5 s, 2.17× (2.36×) |
| Rebuild after an edit | 40.8 → 17.1 s, 2.38× (1.79×) | 71.0 → 32.0 s, 2.22× (2.02×) | 33.9 → 16.5 s, 2.06× (2.16×) |
| Drawings, cold | 1.84 → 0.44 s, 4.16× (4.53×) | 6.83 → 1.41 s, 4.85× (5.63×) | 3.05 → 1.05 s, 2.92× (5.22×) |
| `ploceus build` | 45.8 → 18.6 s, 2.46× (1.86×) | 120.9 → 63.8 s, 1.90× (1.82×) | 79.1 → 60.2 s, 1.31× (1.46×) |

The first three rows are the evaluator as the app calls it. `ploceus build` also gives checks the
quick solve cannot answer a finer one, of up to 100,000 elements and 5 s each. Those gained least,
and some of the time saved goes into checks that used to run out of it: two in f06 and one in f13
now have an answer, one of them a part that fails, and one more in f13 has a full simulation
where it had a simpler formula.

Single designs run from no gain (those that are mostly geometry, such as u34) to 34×. None is more
than 3% slower.

### What was kept

Solving:

- A direct solver (`ploceus-sim/src/direct.rs`): nested dissection and a multifrontal Cholesky
  factor, in single precision where that is enough, used where the factor costs less than the
  multigrid steps it saves: by the mesh alone, never the clock (a mesh with nearly flat elements
  takes about twice the steps, so there it may cost more). Frequencies, shaking, buckling
  and contact ask the same equations tens of times and gain the most.
- A load that gets on badly with multigrid looks at step 30 how many more it needs, and goes on
  with a factor where that is cheaper. One mesh with thousands of nearly flat elements took 349
  steps; now 30 and 13.
- Up to four loads go through multigrid side by side, reading the matrix once
  (`multigrid/together.rs`). Each answer is the same to the bit whoever is beside it.
- The search for frequencies goes on from where it stopped when more are asked for, equations of
  one mesh share their order and pattern, and one push alone is solved once and scaled.
- Bending far: two right-hand sides at once, and a new tangent only when the old one is worn out.

Meshing: a repair round remembers which faces it judged the round before (hardly any are new),
and asks which surface triangles are covered on every thread.

Drawings: a point of an edge asks only the triangles that come nearer than it, the nearest first
and by their boxes, and the views of a sheet, and the sheets, are drawn side by side.

The rest: water in flat columns, air walls side by side, infill walls facet by facet with a mask
of points, making checks that find a face's spots once, moving parts asked about nearest first.

### What was dropped

- A coarse space that also bends (smoothed on the quadratic matrix): 53 steps to 47 and 60 to 44
  at best, for 65 to 200 ms of setup.
- A factor for everything: a chunky mesh of 57,000 nodes takes 82 billion multiplications, twice
  as long as its 70 steps. The limits are where the two cross on the development set.
- Old coarse levels in contact rounds (two to three times the steps), larger blocks in the
  smoother, W-cycles for heat, more kept heat answers, finer grids for hidden lines: nothing, or slower.
- Patches of flat elements solved exactly in every cycle: 68 steps to 52 on one design. The
  factor does better where it matters.
- Judging the faces beside the boundary ahead of time: twice as slow as asking when needed.
- Scaling a kept answer to another load: its last digits would depend on what was asked before.

### Output parity

Drawings, solids and flat patterns byte for byte, and every line the build says, before and after:

- 124 designs of the repository (248 builds): 2,938 files the same; 7 of 25,797 lines differ. One
  strength check that ran out of time is answered, one part has a sixth frequency found, and a
  warmest place moves between points of equal temperature.
- The 36 unseen designs (180 builds): 3 of 2,215 files differ, one drawing at three edits, where
  the new hidden lines are the right ones. 13 of 20,018 lines: ties between equally loaded places;
  the forces in one joint, nearer now to a solve to more figures; and a frequency for a part with a
  loose piece, a made-up number before and refused now.
- The 16 complex ones, whole `ploceus build` reports: 12 the same. One has suggested fixes tried
  that there was no time for, two have the answers above, and one the last digit of two forces.
- 2 threads against 8, on the development and the unseen sets, finer solves included: no file and
  no line differs.
- `scripts/check full`: 1,868 passed, none failed.

A processor without fused multiply-add works them out in software: the same answers, slowly.

### The floor for this round

The 16 complex designs, whole builds, by threads:

| | before, 8 | after, 1 | 2 | 4 | 8 |
|---|---:|---:|---:|---:|---:|
| Cold | 40.1 s | 46.3 s | 32.7 s | 20.3 s | 18.5 s |
| After an edit | 33.9 s | 40.8 s | 26.5 s | 17.8 s | 16.5 s |

This computer does 5.83 times the plain arithmetic on eight threads that it does on one (four of
its cores are slow ones), with nothing shared and nothing read from memory. So the work the kernel
now does cannot take less than 46.3 / 5.83 = 7.9 s cold and 7.0 s after an edit, however it is
shared out: **at most 5.1× cold and 4.9× after an edit**. 10× needs that, and half the work gone too.

What is reached is nearer 2.9× at best: time against threads fits 14.0 s that does not shrink and
33.0 s that does (after an edit 11.9 and 28.8 s, 2.9×). Solves wait for memory, which all cores
share, and a mesh is made one point after another so that it is always the same mesh.

This is a floor for these methods at this accuracy on this computer, not for every kernel there
could be. The same sums on the first two sets, of a build shortly before the last, gave at most
4.3 to 6.0×. An edit costs nearly what a cold build does because it was timed with no kept answers,
and a changed number changes the mesh that most of the time goes into.

The last things tried gave 0 to 4% each. What is left is mostly the finer solves of thin parts,
where flat elements cost both repair rounds and steps. Fewer elements through a thin wall (shells)
would be the next real gain, and would change answers.

## After the audit of the checks, from 4aaef394

25 December 2026, 8 threads, 30 GB, Linux. The audit made strength solves right where they had been too kind, mostly by solving again on
a finer mesh what a coarse one passed by little, and builds were 1.50× the time of 97f288ed for it (45 random past designs,
back to back; the middle design 1.27×, one in ten over 2.2×). There is also no time budget on checks any more, so none is skipped.
Three quarters of the time of a build that has loads is steps of the stress solver and the making of its equations.

| Random past designs, back to back | sum | middle design | nine in ten under | over 1.5× |
|---|---:|---:|---:|---:|
| 45, before this round, against 97f288ed | 1.50× | 1.27× | 2.2× | |
| 36 others, after it, against 97f288ed | 1.21× (149 to 180 s) | 1.13× | 1.88× | 9 |
| 24 others, after it, against 4aaef394 | 0.84× (121 to 102 s) | 0.89× | 1.00× | 0 |

(The same build of the same design takes up to 30% more or less on this laptop: only sums say anything.) What is still slower than 97f288ed is
mostly parts that a coarse mesh passes by little, which are solved again on a fine one.

Answers: 72 designs that had changed or slowed in the comparison before, 791 checks, no line differs from 4aaef394. After that one thing was changed: a part
whose mesh came out between 120,000 and 200,000 elements, with no detail to leave out, was refused; it is solved now (one design of the 72).

### What was kept

- A solve stops at a residual of 2.5e-7, not 2.5e-9: a fifth fewer steps. On 222 checks of 20 designs no printed figure moved;
  at ten times that again, one did.
- How many more steps a load needs is judged at step 30 by its last fifteen steps, not by all: the guess was up to 1.8 times too
  high and is right in the middle now, so fewer factors are made that are not worth it.
- The load cases of a check are worked out side by side: those held only by what is fixed share their equations; those that rest on
  something have their own, three at a time for the memory.
- What was solved is kept for the build by all that it follows from: a longer run often begins with the very mesh a shorter one ended on.
- What rests on something is solved in rounds that differ by a few springs. Where a factor solves it, the factor of the round before
  leads the next for up to ten steps before another is made.
- Which nodes a clamp's rim reaches is asked on every thread (1.1 s to 0.4 s on 155,000 elements).

### What was dropped

- Larger factors for loads that get on badly (up to 4e11 multiplications): one design took twice as long.
- Parts that rest on something boiled down to the points they rest on, as single sheets are: a solid has 300 to 5,000 such points, and
  their square costs more than the rounds (58 designs of 290 have such parts; the factor would be 5 to 900 billion multiplications).
- A mesh between the short run's and the full one's: no nearer the full answer than the short one.

## Large joints, 1 January 2027

Bolted joints with very many places that touch, from d5e852fe, release builds, eight threads, each pair run one after the
other on the same cluster machine. Every round, its steps and the answers are the same to the last digit in both.

| Joint | Places that touch | Before | After |
|---|---:|---:|---:|
| Strip 4 mm thick on a countersunk M6 | 402,000 | 747 s | 587 s |
| Strip 6 mm thick on the same | 184,000 | 212 s | 179 s |
| Cover on an M6 | 364,000 | 488 s | 459 s |
| Strap on an M8 in a tapped hole | 146,000 | 60 s | 55 s |

With the links stored in one piece after that, the second took 204 s where the first of these changes took 220 (a slower
machine), and its conjugate gradients 106 s for 120.

- Samples of the running program showed about half of each round beside the conjugate gradients, most of it in making the
  coarse levels again. Their rows were made on all threads but put together on one, and each piece of 48 rows cleared a
  table as wide as the whole matrix.
- What the links put between the corners, and what stands for them on each corner alone, came from the same products made
  twice.
- Large pages (glibc asking for them, as the allocator does now) took 9, 7 and 2% off three joints, for 5, 12 and 16% more memory. Keeping freed memory instead of
  handing it back did nearly nothing.
- How the parts move as a whole is now found four products at a time: 0.49 s for 0.95 on a mesh of 637,000 elements. How hard
  each place presses, with what lies round it, looks only at the cells within reach of it. Together 0 to 5% off three joints,
  with every digit the same.
- A finer mesh begins with what pressed on the one before, place by place. The place before was looked for within a cell or
  two of the spacing on the whole. Away from a hole with a fine mesh round it there often was none so near, and then it was
  taken to press and to grip in full. On the last mesh of the 6 mm strip that held plates together that should gape, and
  15 rounds went into letting go again. Looked for further off where none is near it takes 2, and the joint 93 s for 158; the
  4 mm strip 274 s for 528, the cover 330 for 422.
  The largest change of 160 figures in other designs was 0.44%, and no check changed sides.
- What only rests on something outside began each finer mesh as if all of it lay there. Where the loads lift one side, that held
  the part down again and with it what stands on it. It now begins as it ended on the mesh before (a part solved alone did
  already). A welded motor bracket on a base that lifts settles a finer mesh in 6 rounds for more than 20, and the same case
  came to its sixth mesh after 322 s for 1272. A glued plate that is pulled up: 2 rounds for 17 on each finer mesh, 4.8 s for 26.8.
  219 figures of other designs are the same in every digit shown.
- Where how parts buckle was asked too, every round of what touches what made a factor of all of the equations: 45 s each on the
  bracket, for 2 to 5 s by multigrid. The rounds now go as they do where it is not asked, and the search at the end makes one
  factor if it needs one at all. Its first mesh took 47 s for 524, one load case on its own 274 s for 767; the first mesh of a
  PETG arm on an M5 in a tapped hole 14 s for 302. The same answers to half a percent; 219 figures of other designs in every
  digit shown.
- How long a weld lasts asked for less than how strong its parts are, so both were solved, for each load case. Where a design
  asks for both, one solve answers both: two small welded brackets took 2.9 s for 5.5 and 6.3 s for 11.2.
- Where loads go on in steps, each step on a finer mesh began as that step had ended on the mesh before, and with it the same
  places beside an edge were off that had just been found to press: of a PETG arm on a screw in a captive nut up to seven tenths of
  the push, five times over. Now only what came or went between two steps there is taken over. A finer mesh begins each step
  with under 1% on the wrong side and takes 46 rounds for 69, the whole 306 s for 670. Of 219 figures of other designs four moved, by at most
  half a percent.
- Results of parts solved together were kept in 400 MB, and all of them thrown away when one more did not fit: of four load cases
  with 800,000 elements each, the checks of each part solved them all again. There is 1 GB for them now, and only those asked for
  longest ago go.
- A welded ladder of 13 rounded tubes spent 160 of its 178 s before there was a mesh, on one edge. How wide a held strip or a pressed one
  is, is found by a walk across it. At a corner of the tube the walk took the way in of the face beside, which is the way
  back, and never ended; and each place far off the part was looked up through all the empty cells on the way to it. The walk keeps its way
  now, and the lookup begins where there are cells: 18 s, the same answer.
  (The width it found was wrong too, and not only there: a block that hangs from strips of 3 to 12 mm passed at up to 1.05 where
  they hold 0.78 by hand. It has 0.77 to 0.81 now. Of 219 figures of other designs 13 moved, all of them blocks and bars held on a strip or in a hole.)
- The motor bracket with all its load cases and all its checks takes 41 minutes. Before these changes it was not done after 2 hours and a quarter.
- The `iter` build leaves small functions of other pieces of a crate as calls. Two of the places that looked slowest in it
  were not in the release build: time only release builds.
