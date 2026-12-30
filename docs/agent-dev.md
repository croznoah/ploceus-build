# Developer tools for agents

The tools that keep an agent's edit-build-test loop short. Each section is one tool: what it
is for, how to call it, what it prints, its exit codes. Every tool prints failures first,
exits with a predictable status, never asks a question and never waits forever.

Start of every task in a fresh worktree:

```sh
scripts/warm-worktree          # seconds; skips the cold compile of every dependency
scripts/check quick            # build + test what your branch touched (iter profile)
```

Before you hand the branch back: `scripts/check full` (the release suite a merge needs).

While you iterate on a kernel or evaluator change, `scripts/dev` reruns the designs and tests
you registered after every save (below). For any kernel change, `scripts/lab` replays every
kernel operation we have ever recorded and says what it fixed or broke (below). When a design refuses and you do not know why,
`ploceus explain`, `ploceus reduce`, `ploceus corpus --only` and `tools/bisect-design.sh` (the
last section).

## Build profiles

- `--profile iter` (Cargo.toml `[profile.iter]`): release optimisation, but incremental and 256
  codegen units, without link-time optimisation. A one-line kernel or solver change rebuilds
  in 11-12 s instead of ~60 s (the table below); the binary runs ~20% slower than release.
  Use it for all iteration: `cargo build --profile iter`, `cargo it -p ploceus-kernel ...`.
  The binary is `target/iter/ploceus`.
- `--release`: what ships and what merges are checked with (`scripts/check full`). No incremental:
  slow to rebuild.
- The desktop app's dev build (`cargo build` or `cargo run` in `ui/`): the app itself at
  opt-level 1; the kernel, solver and evaluator at opt-level 3 and incremental (they are
  dependencies there); debug info and debug assertions on.
- On an overloaded machine set `CARGO_BUILD_JOBS=2`.

### scripts/rustc-wrap: two flags on every incremental build

`.cargo/config.toml` makes `scripts/rustc-wrap` the rustc wrapper of every build started inside
the repository, the app's too. It adds two flags to the crates cargo builds incrementally:
ours, in `iter` and in the dev profiles. Dependencies and release builds are not incremental
and pass through untouched, so what ships and what `scripts/check full` tests did not change.

- `-Zshare-generics=yes`: a crate links to the generic code its dependencies already compiled
  (`Vec<Face>::push`, the sorts and iterators over kernel types) instead of compiling its own
  copy. rustc does this by itself only at opt-level 0, 1, s and z. Without it, a solver change
  that moved a line made ploceus-eval recompile 3.4 MB of such copies: 16 s. It is an unstable
  flag, which the wrapper unlocks on the stable toolchain (`RUSTC_BOOTSTRAP=1`, for our
  crates only).
- `-Clto=off`: no ThinLTO between the codegen units of one crate. `iter` already said so; the
  dev profiles could not say it for our crates alone. With it on, a rebuild optimises every
  changed unit twice, and again the units that inline from it: a one-line kernel change took
  29 s in place of 11.

Run time: the 25 designs of `examples/` build to the same digests with and without the
wrapper, and in the same time in `iter` (ten of them, cold: 6.1 s of CPU both ways). In the
app's dev build the kernel, solver and evaluator lose their ThinLTO and run slower for it:
measured in `iter`, the same ten designs take 6.1 s of CPU without it and 5.2 s with it.

`PLOCEUS_PLAIN_RUSTC=1` builds without the two flags (to compare, or if a new toolchain drops
the first). rustc throws away a crate's incremental cache when its flags change, so the first
build after pulling this, and after every switch, compiles each of our crates whole (about
75 s for the CLI); a worktree warmed before it also rebuilds its dependencies once (`iter` got
`strip = "none"`; `scripts/warm-worktree --force` copies them again).

### What a rebuild costs

M1, 8 cores, nothing else running, December 2026. One line added inside a function, then the
command. "Whole" is the kernel and the evaluator as one crate each, with the wrapper; "split" is
the crates as they are now (below).

| Edit in | Command | Whole | Split |
|---|---|---|---|
| kernel: `ploceus-solids` (booleans, meshes, topology) | `cargo build --profile iter -p ploceus-cli` | 11.0 s | 6.3 s |
| kernel: `ploceus-blends` (blends, shells, sweeps) | same | 11.0 s | 5.5 s |
| kernel: `ploceus-kernel` (files, STEP, text, deform) | same | 11.0 s | 4.2 s |
| solver | same | 12.0 s | 11.9 s |
| evaluator: `ploceus-parts` (expressions, features) | same | 17.4 s | 5.6 s |
| evaluator: `ploceus-checks` (motion, printing, making) | same | 17.4 s | 8.8 s |
| evaluator: `ploceus-studies` (strength, heat, physics) | same | 17.4 s | 5.9 s |
| evaluator: `ploceus-eval` (order of a build, digest, fixes) | same | 17.4 s | 3.8 s |
| kernel (solids) | `cargo it -p ploceus-kernel --no-run` | 10.9 s | 5.6 s |
| solver | `cargo it -p ploceus-sim --no-run` | 11.7 s | 11.8 s |
| kernel (solids) | `cargo it -p ploceus-eval --no-run` | 11.6 s | 6.7 s |
| solver | same | 12.8 s | 13.5 s |
| evaluator (parts) | same | not timed | 5.6 s |
| kernel (solids) | `cargo build` in `ui/` | 17.5 s | 10.9 s |
| solver | same | 19.4 s | 19.3 s |
| evaluator (parts; checks) | same | not timed | 9.6 s; 18.1 s |
| the app | same | 3.8 s | 4.0 s |

Before the wrapper a solver change took 21.6 s to reach the CLI, a kernel change 49-69 s to reach
the app.

### The layers of the kernel and the evaluator

A rebuild costs what the edited crate's size makes it cost (below), so both are split into
crates that stand on each other:

| Seen from outside as | Crates, lowest first |
|---|---|
| `ploceus-kernel` | `ploceus-solids`, `ploceus-blends`, `ploceus-kernel` |
| `ploceus-eval` | `ploceus-parts`, `ploceus-checks`, `ploceus-studies`, `ploceus-eval` |

- Each hands on all of the crate below (`pub use ploceus_solids::*`), so `crate::topo` or
  `crate::expr::check_text` is written the same in every layer, and whoever uses the kernel or
  the evaluator names only `ploceus_kernel` and `ploceus_eval`.
- A module can have a part in more than one layer: `expr` in `ploceus-parts` evaluates, `expr` in
  `ploceus-checks` answers `check` lines and hands on the first. Methods a higher layer gives a
  lower layer's type are a trait there: `expr::Checking`, `checks::{Measures, Weighs, Moves}` on
  `Ev`, `capture::RunAgain` on a recorded kernel call.
- **Put new code in the highest layer that can hold it.** If a lower crate needs something from
  above, move that thing down (a type, a constant), as `reports.rs`, `settings.rs` and
  `simulated.rs` did.
- Unit tests that build a whole design are in `ploceus-eval/src/built.rs`, those that need a blend
  in `ploceus-blends/src/built.rs`; the integration tests are where they were.
  `cargo test --profile iter -p ploceus-kernel --lib` runs the top layer's unit tests alone: name
  the crate the code is in.
- What answers kept on disk go by (`PLOCEUS_ANSWERS_OF`) is a hash of all these crates, made by
  `ploceus-eval/build.rs`: a new crate must be added to its list.

The shipped build is as fast as it was: the same ten designs take 3.1 s, 4.9 s of CPU, either way.

What follows from it:

- **Test with `cargo it -p <crate> <filter>`** (an alias in `.cargo/config.toml` for
  `cargo test --profile iter --test integration`). `cargo test -p <crate>` compiles the
  library a second time for its unit tests and links every example and binary of the crate
  before it runs anything: the same wait or longer, and twice the CPU, which is what other
  agents on the machine feel. Unit tests in `src/`: `cargo test --profile iter -p <crate> --lib`.
- **Does it compile?** `cargo check --profile iter -p ploceus-cli` answers in under 3 s after a
  kernel or a solver change, for every crate up to the CLI (no code is generated; the first
  one in a worktree takes about 25 s).
- **An edit that adds or removes no line is about twice as fast** (measured
  before the split: 5 s for the CLI in place of 11). Moving a line changes the line number in every panic message below it in the
  file, and the code holding those is generated again.
- **The crate you edit sets the floor.** rustc puts all of a crate's code for one generic
  type of another crate into one object file: every `Vec<T>` with the closures passed to it
  inlined, every `.map(...)`. A changed closure or a moved line regenerates such an object whole,
  on one core, whatever is done above. It shrinks with the crate, which is what the split is for.
  The solver (`ploceus-sim`, 40K lines) is still one crate, and now the slowest edit.
- For a kernel change, `scripts/lab` (below) rebuilds the kernel's crates alone and needs no evaluator.

Tried on this tree and left out, each measured on the 11 s rebuild of the whole kernel: the parallel
front end (`-Zthreads=8`: 0.1-0.7 s saved), opt-level 2, 1 or s for our crates (9.3-11.4 s,
and at 1 the designs take 7% more CPU), MIR inlining (1 s at best), `-Zlocation-detail=none`
(0.3 s). `-Zincremental-ignore-spans` undoes the cost of a moved line (3.8-7.9 s), but rustc
1.100 then crashes in the crate above the edited one (`no entry found for key` while decoding
its cache), and panic messages would name stale lines. A faster linker has nothing to win: a
link takes 0.4-0.8 s. Not tried, because it needs a nightly toolchain: the Cranelift code
generator, which builds faster by not optimising (no inlining, like a debug build).

## One test binary per crate

Every crate's integration tests (`crates/<crate>/tests/*.rs`) build into one test binary,
`integration`, instead of one binary per file. Each file is a module named after it:

```sh
cargo it -p ploceus-eval                            # the crate's integration tests
cargo it -p ploceus-eval fits::                     # one file (tests/fits.rs)
cargo it -p ploceus-eval fits::a_test_name          # one test (substring match)
cargo it -p ploceus-eval -- --exact fits::a_test_name
cargo it -p ploceus-eval -- --list                  # every test name
cargo test --profile iter -p ploceus-eval           # unit tests, examples and binaries too
```

`cargo it` is `cargo test --profile iter --test integration` (`.cargo/config.toml`): it builds
the library once and this one binary ("What a rebuild costs", above).

`--test <file>` no longer works for files inside the shared binary: use the `<file>::`
filter (a substring match: `fits::` also runs `print_fits::`, if there is one; add
`-- --exact` with a full name to run exactly one test). Unit tests in `src/` are still `--lib`.

**Adding a test file:** just create `tests/<name>.rs`. It is picked up by itself (the list is
generated by `tools/testmods/build.rs` into a tiny helper package, `tests/harness/`, so adding
or editing a test file rebuilds only the test binary, never the crate's library). Helpers
shared by several files go under `tests/support/` and are included with
`#[path = "support/x.rs"] mod x;` as before; files directly in `tests/` are test modules.

**All files share one process**, and the tests of every file run in parallel with each
other. So a test must not:

- set environment variables the library reads (`std::env::set_var`), change the current
  directory, or install a panic hook for the whole process;
- depend on a process-wide counter, cache or setting staying as it left it (the FEA cache
  settings in `ploceus_eval::sim::fea`: hold `ploceus_eval::sim::fea::test_turn(timing::starved())`
  while you change or rely on them);
- write to a fixed temp path another file also uses (put the file's name in the path).

A file that cannot avoid that gets a binary of its own: add to the crate's Cargo.toml

```toml
# Own binary: <why, in one line>.
[[test]]
name = "<file>"
path = "tests/<file>.rs"
```

and it leaves the shared binary by itself. Today: `ploceus-eval` `rebuild_cache`,
`round_budget` and `round_outside_outlines` (set `PLOCEUS_NO_CACHE` / `PLOCEUS_ROUND_BUDGET_S`), `ploceus-kernel` `pair_cache`
(reads the process-wide pair-cache counters). Run them with `--test <file>` as before.

**No test says how fast something is.** How long a thing takes hangs on what else the machine does,
and such tests failed on good code. Time a change with `scripts/profile` or `scripts/compare-edits`.

## scripts/warm-worktree

A fresh worktree's `target/` is empty, so the first build compiles every dependency (wgpu,
naga, spade, ...) from cold. `scripts/warm-worktree` copies the main checkout's `target/iter`
and `target/release` into this worktree's `target/` as btrfs reflinks (instant, no disk space
until cargo writes), then removes the workspace crates' own build units so they are rebuilt
from this worktree's sources. Dependencies are reused.

```sh
scripts/warm-worktree                     # iter and release
scripts/warm-worktree --profiles iter     # one profile
scripts/warm-worktree --from /path/target # another source target dir
scripts/warm-worktree --force             # replace a profile already built here
```

Prints one line per profile: `warmed iter: 814M by reflink in 0.6 s from ... (7 workspace
units left to rebuild)`, or `skip ...` with the reason. The main checkout's finished outputs
(`target/<profile>/ploceus`, `lib*.rlib`, `examples/`) are not copied: build before you run
`target/iter/ploceus`. It never hardlinks (cargo writes
files in place, which would write into the main checkout's build); without reflink support it
falls back to a plain copy. If the main checkout is building that profile it waits up to
120 s (`WARM_LOCK_WAIT`), then skips it. Exit 0 when every profile is warm, 1 on a skip or a
failed copy (harmless: the build just starts colder), 2 on bad usage.

**Workflow agents:** call it once, first thing, from the worktree root, before any cargo
command: `scripts/warm-worktree || true`. It is safe to call again (a built profile is left
alone).

## scripts/check

The test tiers. Builds the tests, runs them, and prints only what failed.

```sh
scripts/check quick              # iter: crates your branch changed + the crates above them
scripts/check crate kernel       # iter: one crate (ploceus-kernel or kernel)
scripts/check topic joints       # iter: one kind of question, slow tests too (joints, stress, buckling, heat, motion, printing)
scripts/check full               # release, whole workspace: what a merge needs
scripts/check nightly            # release: the slow ones `full` leaves out (#[ignore = "nightly: why"])
scripts/check crate eval fits::         # a test filter (same as: -- fits::)
scripts/check crate eval -- --ignored   # anything after -- goes to every test binary
```

One-line edits, as the app and `ploceus mcp` rebuild them (one process, caches kept), have a
benchmark of their own; `--verify` also builds each edited design cold and compares the two
digests. Run it after touching a cache, or anything a feature line can read (`eval/src/reads.rs`
records what each step looked up; a lookup that bypasses it would give a stale part):

```sh
cargo run --release -p ploceus-eval --example edits -- --per 4 --verify examples/*.weave
```

### The warm helper: timing a cold build

`ploceus build`, `render`, `probe`, `drawing` and `edit` hand their work to a helper process the
first of them starts (`ploceus-cli/src/warm.rs`), so a second build is not a cold one. To time or
debug a build by itself set `PLOCEUS_WARM=off` (`PLOCEUS_NO_CACHE=1`, `PLOCEUS_TIMES=1` and every
other debugging variable do it too; the scripts here set it). Each newly built binary gets a
helper of its own, and an old one ends after 15 idle minutes, or with `ploceus warm stop`.
`tests/warm.rs` checks that warm and cold print the same. After a change to it run that
file on every system (`scripts/remote run -- cargo test --profile iter -p ploceus-cli --test
integration -- warm::` is the Mac; `git add` new files first, the snapshot leaves out untracked
ones). What it asks of the system is in
`warm/sys_unix.rs` and `warm/sys_windows.rs`. What a design's folder holds is part
of a step's key except for files no design reads (`cache::NEVER_READ`): a new kind of file that
designs can read must not be in that list. A process-wide switch that changes results must
be in `cache::surroundings`.

`quick` diffs against the merge base with the main checkout's branch (`--base REF` to pick
another), counting uncommitted and untracked files. A change under `examples/`, `corpus/` or
`agent-eval/` tests ploceus-eval and ploceus-cli; `scripts/` tests ploceus-cli (its `dev_tools`
test); the root Cargo.toml or Cargo.lock tests everything; `docs/` tests nothing.

Output, failures first:

```
FAIL crates/ploceus-kernel/tests/fuzz.rs:212 fuzz::round_trip: case 17 leaked a face; rerun: cargo test --profile iter -p ploceus-kernel --test integration -- --exact fuzz::round_trip
TIMEOUT ploceus-eval test integration: still running after 900 s: printing::slow_one; rerun: ...
FLAKY under load (passed alone) crates/ploceus-sim/tests/thermal.rs:176 thermal::fast: took 81 ms; rerun: ...
check quick (iter, 3 crates, 6 test binaries): FAIL — 1210 passed, 1 failed, 1 timed out, 1 flaky under load, 12 ignored, in 312 s (log: target/check/quick.log)
```

A failed test whose body reads the clock (or whose message is about time) is run again
alone; if it passes alone it is listed as `FLAKY under load` and does not fail the check.
Every test binary has a timeout (`--timeout S`, default 900 s, `full` 1800 s; the build
`--build-timeout`, 1800 s). The full output is in `target/check/<mode>.log` and the result
in `target/check/<mode>.summary` (`crate-<name>.summary` for `crate`), which says `RUNNING`
until this run ends. If check is killed (a tool-call timeout, a sandbox ending the shell), its
cargo and test processes die with it.

Exit: 0 passed, 1 a test failed or timed out, 2 bad usage, 3 the build failed (the first
errors are printed, without warnings).

`scripts/check full` takes longer than a 10-minute tool call (about 11 minutes on a quiet
machine). Start it so it outlives the call, then poll the summary:

```sh
setsid nohup scripts/check full > /dev/null 2>&1 &
cat target/check/full.summary      # RUNNING ..., then the failures and the summary line
```

`RUNNING ... (pid N)` with no process N left means that run was killed: start it again.

## What warm-worktree, check and the test layout buy (measured, December 2026)

8-core laptop, `CARGO_BUILD_JOBS=2`, load 2-14 from other agents; old layout (one binary per
test file, d342bf4) and new run back to back:

- Running a crate's tests (iter, already built): ploceus-kernel 72 s to 38 s, ploceus-sim 84 s to
  55 s, ploceus-eval 256 s to 185 s. Every file's tests now run in parallel with the others.
- Rebuilding a crate's tests after a one-line change in its `src/`: iter, ploceus-eval 16.4 s to
  13.3 s, ploceus-kernel 3-5 s to 1.4-2.5 s, ploceus-sim 1.5-3.3 s to 0.6-1.2 s; release,
  ploceus-eval 73.5 s to 63 s, ploceus-kernel 37 s to 33 s (the library rebuild dominates).
- **Editing a test file costs more in release:** the crate's whole test binary compiles again
  (ploceus-kernel 0.3 s to 15.5 s; ploceus-eval about 50 s). In iter it is 1-3 s either way.
  Iterate on tests with `--profile iter`.
- A fresh worktree's first `cargo build --profile iter -p ploceus-cli`: 134 s cold, 84 s after
  `scripts/warm-worktree` (0.2 s). The rest is the workspace's own seven crates.

## scripts/lab: the whole kernel judged after every edit

The fastest way to work on the kernel. Every boolean, fillet, chamfer, shell and offset the
corpus, the failed agent attempts, the failure families and the eval designs ever asked for is
stored with its exact operands (68,318 distinct cases in `target/lab/cases`, 19 GB). The lab rebuilds
only the kernel and replays them in parallel: no language, no evaluator, no designs to rebuild.

    scripts/lab --rebase       # once, before you edit: the kernel as it is now is the base
    scripts/lab --failing      # 5-8 min: what does not build today; what did the edit fix?
    scripts/lab --quick        # ~20 s: every case the base did in under 150 ms; anything worse?
    scripts/lab                # ~12 min on 8 cores: every case, before you hand over
    scripts/lab --only <id|design|call|outcome text>      # one family or one case
    scripts/lab --accept       # the last full run becomes the base, once you have read it

    scripts/lab --laws         # ~3 min: also checks volume(a+b) + volume(a*b) = volume(a) + volume(b), and the cut's

It prints WORSE, SHAPE CHANGED (still valid, but another volume, area or face count), fixed,
fails differently and slower, then one summary line; exit 1 if anything is worse or changed
shape. Timings come from one loaded run: rerun a `slower` case with `--only` before believing it.
Add new designs with `scripts/lab --record F.weave...`; `scripts/lab --help` has the rest. It is
not a substitute for `scripts/check`: it knows nothing of the evaluator or of new operand shapes
that an earlier operation now makes.

**Valid is not right.** The lab asks whether a result is sound, not whether it is the shape asked
for: a round that stops short of its corner is sound too. For a blend there is a cheap answer by
hand. As its size `s` goes to nothing, the change in volume over `s^2` goes to a sum along the
picked edges: `tan(a/2) - a/2` times the length for a fillet, `sin(a)/2` for a chamfer (`a`: the
angle between the two faces' normals; minus on outside edges). Build at two or three small sizes,
carry the line on to 0 and compare; then see that the full size lies on the same line. On
2026-12-29 that found 17 recorded shapes that every other check had passed, 16 of them 3 to 15%
short.

### Why a boolean fails: loose ends

The curves where two solids' faces meet close up in loops. `PLOCEUS_BOOL_DEBUG=1` prints a line
`loose section end ...` for each vertex where one stops short, with the face pairs that meet
there and how far the nearest edge, vertex and other section are. A gap of 1e-5 to 1e-2 mm is a
crossing placed badly or a tiny piece not found; a large one is a whole branch missing; none at
all points at the pieces' order round a vertex or at the mesh. `mend at ...` lines show the second
try (`Fuse::mend`): the curve followed from each loose end in every pair of faces there.

### Where the time goes: scripts/profile

    scripts/profile F.weave... [--top N] [--stacks TEXT]

samples builds on the Mac (about a minute for three designs) and lists the hottest functions,
with their callers under `--stacks`.

`PLOCEUS_TIMES=1 ploceus build F.weave` prints how long each stage of one build took, on any machine. Under a processor-time limit (`ulimit -t 90`, the agent's shell) a build that comes near it prints what it was doing and the digest so far, and exits 124 (`crates/ploceus-cli/src/limit.rs`).

### How a build is spread over the cores (ploceus_kernel::par)

The threads are started once and kept. `par::map` (and `try_map`, `both`) puts its items up for
them; a thread that waits for the last of its own items helps with work those items made and with
nothing else. Results come back in input order, and must not depend on the number of threads: the
`threads` relation above and `PLOCEUS_THREADS=1` check that.

- **Spare work.** What a build will need later is offered to idle threads early: each part's mesh
  and checks as soon as its body is done, the late phases (printing, physics, looks) while the parts
  still build (`ploceus-eval/src/ahead.rs`). Spare work is dropped when its answer is no longer
  wanted, never holds up a thread that has real work, and leaves its answer in the same memo the
  build itself reads. Two threads that want the same answer share one run of it (`par::Doing`).
- **Remembered answers.** Meshes, mass integrals (per face, and per edge of a face), sweeps,
  pairs of faces, nearest points between meshes, joined parts of a mechanism, airflow solves and
  FEA's volume meshes are kept by a fingerprint of all they depend on. A remembered answer must be the
  answer bit for bit, so anything it reads (a tolerance, a flag, a budget) belongs in the key.
- The simulation crate knows nothing of the kernel: `ploceus_sim::pool` takes the pool from it.

### Speeding up numerical code without losing digits

Four shortcuts once went into the geometry in one commit, looked harmless on every example, and
broke eleven tests: they are written down here so they are not tried again.

- **A cheaper Gauss rule.** Volume is polynomial along a spline's span; area is a square root and is
  not. Six points in place of twenty put the area of a small loft 0.1 mm^2 off
  (`mass.rs`, `span_rules`).
- **Integrating along the other parameter.** Correct only where the outline closes in it. At a round
  that shrinks to a point it does not (`closes_in_u`): one face was 800 mm^3 off.
- **A first-derivative Newton to put a point on a surface.** It converges as fast, and near a fold
  onto the other sheet. A pcurve's own track is the answer wherever it is already on the point.
- **Closed forms for polynomial roots.** Where two surfaces touch, the roots are double and the sign
  of the discriminant is round-off. The bracketing solver in `curve.rs` finds them.

So: compare volume and area of every part at full precision with the commit before (they agree to
1e-9 when nothing is wrong; mirrored faces should agree with each other), and run `scripts/check
full`, not just the examples. The printed digits will not show it.

## scripts/dev: hot reload

Register the designs, tests and fuzz cases your change is about once. After each edit to the
kernel or evaluator, `scripts/dev wait` gives their new results: ploceus rebuilt with
`--profile iter` (incremental), each target rerun, and what changed since you last looked.
You never run cargo by hand, never sleep, and never read a wall of passing lines.

    scripts/dev add examples/column.weave corpus/new/hook.weave   # designs (any .weave path)
    scripts/dev add 'test:-p ploceus-kernel fillet::edge'     # cargo test --profile iter <args>
    scripts/dev add fuzz:round:0x1234:17                           # fuzz_nightly --seed 0x1234 --case round:17
    scripts/dev watch          # start this worktree's daemon (idempotent; survives your shell)
    ... edit crates/ploceus-kernel/src/... ...
    scripts/dev wait           # block until results match the tree as it is now (100 s max); print them
    scripts/dev status         # last results now, without waiting (says if they are stale)
    scripts/dev status --full examples/column.weave   # the whole digest diff (or digest)
    scripts/dev run            # one rebuild + rerun in this process, no daemon
    scripts/dev list | rm <target> | log [N] | stop

A test target whose filter names a file of the crate's integration tests is quicker with
`--test integration` in it (`'test:-p ploceus-kernel --test integration fillet::edge'`): without
it every run also builds the crate's unit tests and examples, the library twice (`dev add`
says so).

What `wait` and `run` print, in this order:

    dev: run 7 at 18:21:39, rebuilt in 8.2 s, whole run 9.7 s
    BUILD FAILED (1 error); targets below are from the last good build:
      crates/ploceus-kernel/src/mesh.rs:96:9: error[E0425]: cannot find value `x` in this scope
    not ok:
      examples/a.weave: refused E0904, 1.2 s  [now refuses (was ok); new E0904]
        -part a (PLA): 40 x 30 x 5 mm ...            <- digest against its last clean build
        +error[E0904]: the round does not fit ...
      test:-p ploceus-kernel fillet::edge: fail: 3 passed, 1 failed, 4.0 s  [now fails (was ok)]
        crates/ploceus-kernel/tests/fillet.rs:12:5: assertion failed: ok
    changed:
      examples/b.weave: ok, 2.1 s  [time 1.2 s -> 2.1 s (cpu 1.1 s -> 2.0 s)]
    unchanged: examples/c.weave ok, 38 ms; fuzz:round:0x1234:17 ok, 0.3 s

- "changed" is measured against the results you last saw from `wait` or `run` (not against
  the daemon's previous run), so two quick edits still show everything they changed.
- Design statuses: `ok`, `refused` (the build has errors; codes listed), `checks fail`,
  `crash` (a panic, with its location), `timeout`. Tests: `ok`, `fail`, `build error`,
  `no tests ran` (the filter matched nothing), `timeout`. Fuzz: `ok`, `fail`, `crash`,
  `timeout`. "time" changes are flagged on CPU time (1.5x and 0.3 s apart), which load
  changes little.
- Exit status: 0 the build succeeded and every target is ok; 1 the build failed or a target
  is not ok; 2 usage (unknown command or argument); 124 `wait` timed out. The default
  timeout, 100 s, is under a shell tool's usual 120 s limit; raise it with `--timeout SECS`
  (or `wait 300`) only together with your tool's limit. On a timeout the daemon keeps
  building: just `dev wait` again.
- Designs build with `PLOCEUS_NO_HISTORY=1 PLOCEUS_SIM_CACHE=off`, so a kernel change is never
  hidden by a cached FEA result or a recovery note. Up to 3 run at once (`DEV_JOBS`); tests
  run one at a time after them.
- Only what changed reruns: editing a design reruns that design alone (no cargo); editing
  anything under `crates/` or the cargo files rebuilds and reruns everything.
- Give tests a package and test file (`test:-p ploceus-eval fixes::some_name`): a bare
  filter builds every crate's test binary in the workspace (minutes).
- The daemon polls (no inotify here; a poll of the ~500 files under crates/ costs 5-12 ms),
  debounces 0.3 s, and starts the build as soon as you save, so it builds while you are still
  thinking. An edit to crates/ while targets run abandons them and starts again (a build in progress is let finish: its incremental work is kept). It exits
  after 4 h without changes (`watch --idle SECS`) or when the worktree is gone.
- `wait` needs no `watch` first: if no daemon is running (never started, or a sandbox killed
  it) it starts one (exits after 15 idle minutes) and waits on it, so its timeout holds. If
  no daemon can start it does the run itself. A `dev run` and the daemon never build at once
  (a lock file). `dev stop` kills a build in progress; a cut-off build is not a result.
- The worktree is the one your shell is in (nearest folder with `Cargo.toml` and
  `crates/ploceus-cli`), whichever checkout's `scripts/dev` you run; each worktree has its own
  daemon and state.
- State is in `target/dev/` (`state.json`, `daemon.log`; delete the folder to start over).
  `CARGO_BUILD_JOBS` and the rest of your environment at `watch` time are the daemon's.

Measured on this laptop (8 cores, load average 22-29 from other agents' builds the whole
time, `CARGO_BUILD_JOBS=2`), a one-line edit inside a kernel function body with three
registered designs (column, perforated_plate, shaft_bracket; 1.5-3.5 s to rerun together):

| | edit to result |
|---|---|
| before d342bf4: `cargo build --release` + 3 `ploceus build` by hand | ~60 s build alone (commit note) |
| `cargo build --profile iter` + 3 `ploceus build` by hand, sequential | 9.6, 11.4 s (37 s once) |
| `dev wait` right after the edit (daemon) | 10.4, 11.0, 14.4, 19.2 s |
| `dev wait` 5 s after the edit (the agent thinking) | 12.1, 14.8, 18.7, 23.7 s, of which waiting 7-19 s |
| re-measured by a verifier at load average 33-38: `dev wait` right after the edit | 32, 62, 30, 21 s |
| same time and load: `cargo build --profile iter` + 3 `ploceus build` by hand | 34, 32, 33, 25 s |
| verifier, load average 12-15: `dev wait` right after the edit | 11.6, 9.6, 7.9, 6.3 s |
| same time and load: by hand | 5.2, 7.4, 5.0 s |

So the daemon does not make rustc faster: it removes the cargo and sleep management, and
gains time only when the agent is still thinking while it builds. At load 12-15 an edit
gives results in 6-12 s, under the 15 s target; at load 33-38 it is 20-60 s, all rustc.
Nothing here was measured on a quiet machine. An edit made
while a build runs waits for that build to finish first (its incremental work is kept), so
a second quick edit can cost one extra build.

Under that load nearly all of it is rustc: ploceus-kernel 8-24 s, ploceus-eval alongside it,
then ploceus-cli compile + link 1.0-1.5 s; the daemon itself adds ~0.7 s (debounce and polls).
The first rebuild after a large change (a cold build, a `git checkout`) is slower: 25-65 s.
A fresh worktree's first build is cold: 6 min 38 s at 2 jobs under this load.

### Why not true hot code reload

Reloading ploceus-kernel/ploceus-eval as a dylib inside a long-running host (hot-lib-reloader,
or Dioxus subsecond's binary patching) was considered and not done:

- It would save only what comes after rustc: linking ploceus (a no-op-change rebuild of
  ploceus-cli, compile + link, measured 1.0-1.5 s) and starting the process (a 40 ms design
  builds in 40 ms end to end). The 8-24 s is rustc recompiling the edited crate and its
  dependents, which a reloader needs just the same.
- Nothing worth keeping survives a kernel change: the evaluator's rebuild cache is keyed on
  the design's content, not the kernel's code, so a reloaded kernel would serve stale parts;
  parsing a design takes milliseconds.
- Rust has no stable ABI: a changed struct layout, a `LazyLock`/`thread_local` cache or a
  trait object across the boundary breaks or silently misbehaves after a reload; subsecond
  needs its `dx` CLI and a dependency in the binary (neither installed, and installing
  software is out of scope here).

## Debugging a refusal: explain, reduce, dumps, corpus finder, bisect

### The failure record (ploceus_kernel::fault)

Every `KernelError` carries `fault: Fault`, the failure as data, kept through every layer
(kernel, evaluator, digest, explain, reduce):

- `op`: the operation the caller asked for (`union`, `fillet`, `shell`, `offset`, ...), and
  `within`: the outer operations it ran inside (a boolean inside a loft along, an import);
- `stage`: where in the operation it stopped: `intersect`, `split-edges`, `build-subfaces`,
  `classify-subface`, `zero-thickness`, `sew`, `validate`, `near-touch`, `blend-size`,
  `blend-trace`, `blend-terminate`, `junction-check`, `offset-face`, `budget`, ...;
- `kind`: what went wrong (`rebuild-face`, `crossing-edges`, `invalid-body`, `too-tight`,
  `face-too-narrow`, `zero-thickness`, `reaches-past`, `leans-away`, `tool-step`, ...);
- `entities`: the faces and edges involved, each with its role (`face`, `narrow`, `eaten`,
  `corner`, `side`, `tool`, ...), body, index, feature tag, surface or curve kind and tolerance;
- `numbers` (`width`, `size`, `largest`, `gap`, `open edges`, ...), `consequence`, `at` (a point);
- `detail` (only when captured or dumped): the face's UV loops and the marched curves.

Code decides on these fields (`e.is(FaultKind::TooTight)`, `e.fault.number("largest")`,
`e.fault.entity("narrow")`), never on the message text; the message and hint are for people.
`fault.signature()` (`union/build-subfaces/rebuild-face[face:spline]`: op, stage, kind, entity
kinds) names the defect regardless of design. The digest keeps its codes and fix lines and adds
`= kernel: <record>` under a kernel refusal; `--json` diags carry `kernel` and `signature`.

### Failure snapshots (PLOCEUS_DUMP_FAIL) and replay

    PLOCEUS_DUMP_FAIL=/tmp/fails ploceus build d.weave          # or any test, fuzz run, corpus
    cargo run --profile iter -p ploceus-kernel --example replay -- /tmp/fails/<pid>-000-feature_boolean-union
    cargo run --profile iter -p ploceus-kernel --example replay -- --all /tmp/fails
    cargo run --profile iter -p ploceus-kernel --example replay -- <fixture> --promote <name>

With `PLOCEUS_DUMP_FAIL=<dir>` every refused top-level boolean, blend, shell or rest-of-outline
writes a fixture `<dir>/<pid>-<n>-<call>-<op>/`: the operands (`a.brep`, `b.brep`), the call
(`call.txt`, one line), `failure.json` (the record above, with message and hint), `repro.rs`,
and for a face that could not be rebuilt `uv.svg` (its UV loops, the marched curves, the
failure point in red) and `curves.txt`. `ploceus explain` writes the same fixture into
`<out>/fixture/`. `replay` reruns the call on the operands (milliseconds for most booleans),
says whether it fails the same way (same signature), prints the record and traces each entity
with its edges' and vertices' tolerances against `tol::LINEAR`; exit 0 same, 1 differs.
`--promote <name>` copies it to `crates/ploceus-kernel/tests/fixtures/<name>/` with `expect.txt`
(`refuses <signature>`, or `valid` once fixed: edit it when the kernel fix lands);
`cargo it -p ploceus-kernel fixtures::` replays every kept fixture.

Build the tools with the iter profile (`cargo build --profile iter -p ploceus-cli`, then
`target/iter/ploceus ...`); they need no other setup. Options may come before or after the
file; an unknown option, an option without its value or a second file is a usage error
(exit 2), never silently ignored.

### explain: why a feature refuses (ploceus explain)

    ploceus explain <file.weave> [--feature part.feature] [--out dir] [--radius mm] [--no-render] [--time 120s]

Builds the design with the kernel keeping every failed operation and its operands, then, for
the feature asked for (default: the first error; with no error, the first part whose mesh is
broken), prints:

1. the error as the build reports it (code, line, fix) and the other errors' paths;
2. `== inputs`: the part's features with status and box (`>>` marks this one), and the
   params used on its line;
3. `== kernel`: the kernel call that failed, as Rust (`blend_sized(&b, &[EdgeId(3)],
   BlendKind::Fillet, Size::constant(1.5), "r")`), its error and hint, other failing spots,
   and the other kernel failures of the build (retries and fallbacks). When no kernel call
   failed, the evaluator refused on its own, and the operand shown is the part before the line;
4. `failure point`: from the message `(x, y, z)`, else the failed spot, else the first edge
   given, else the feature's box; looked around within `--radius` (default 3 x the blend size
   or wall, 3..20 mm);
5. `== operand <name>`: size, counts, validity, then the faces (index, tag, distance, surface
   and its parameters), edges (`*` = given to the operation) and vertices within the radius;
6. `== reproduce`: the operands saved as B-rep dumps, read back and the call replayed on them
   (`fails the same way in 60 ms`; "fails differently" or "SUCCEEDS" means the failure needs
   state the dump does not carry, such as a time budget), and a kernel test, also written to
   `repro_test.rs`:

        #[test]
        fn repro_box_tab_top() {
            use ploceus_kernel::*;
            let load = |p: &str| dump::load(&std::fs::read_to_string(p).unwrap()).unwrap();
            let b = load("/abs/path/.ploceus-explain/design.box.tab_top/box_tab_top-b.brep");
            let r = blend_sized(&b, &[EdgeId(135), ...], BlendKind::Chamfer, Size::constant(0.6), "tab_top");
            let b = r.unwrap_or_else(|e| panic!("{e}"));
            assert!(check(&b).is_valid(), "{:?}", check(&b).problems);
        }

   For a broken mesh the test asserts `validate_mesh` on the dumped part.
7. `pictures:` `overview.png` (four views, faces involved in orange) and `close.png`
   (zoomed on the failure point, marked by a small grey cube).

Files go to `.ploceus-explain/<design>.<part.feature>/` (git-ignored) unless `--out`. Exit 0
when it explained something (or `nothing to explain` for a clean build); 1 when the build
panicked (it prints the panic and the kernel failures before it) or ran past `--time`; 2 on
a usage error or a `--feature` with no error.

For a refusal you must fix in the kernel: paste the test into an existing file under
`crates/ploceus-kernel/tests/` and iterate on it: each run replays only the failing call
(15-135 ms for most corpus refusals instead of a 1-4 s design build; 3.9 s for organizer,
whose blend is itself the slow part) and its output is the kernel error alone. Rebuilding
after a kernel edit takes about as long for the test as for `ploceus` (10-16 s each here). To commit it, move the `.brep` files under
`crates/ploceus-kernel/tests/data/` and load them with
`concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/...")`.

Kept: the outermost failure of `boolean`, `feature_boolean`, `blend_sized` (and `blend`),
`shell_varied` (and `shell`) and `rest_of_outline`. A refusal from extrude, sweep, revolve,
offset, draft or full round shows as an evaluator refusal with the part before it.

### reduce: the smallest design that still fails (ploceus reduce)

    ploceus reduce <file.weave> --keep <what> [--loose] [-o out.weave] [--emit dir] [--time 60s] [--jobs n] [--cap 20s]

`--keep` is the problem that must stay:

- a code (`E0520`): by default with the same message and fix line, numbers aside, and for a
  kernel refusal the same failure signature (op, stage, kind, entity kinds), so it does not
  wander off to another refusal or another kernel defect with that code; `--loose` takes any
  message;
- `panic`: a panic at the same `file.rs:line`;
- `invalid`: a part's solid or mesh is broken (what `ploceus corpus` counts as invalid);
- `timeout`: the build runs past `--cap` (default 20 s here; give a long `--time`, e.g. 10m);
- anything else: a regular expression on the digest and the first refusal
  (`--keep 'pass through each other.*cross'`).

Each try is a `ploceus classify` child (a panic or hang is a result), `--jobs` at once (default
half the cores, at most 4), capped at 3 x the first build's time (5..60 s) or `--cap`. A child
also stops itself 5 s after its cap, so killing `reduce` (a shell call that timed out) leaves
no build running. Tries are written beside the design as `.ploceus-reduce-<pid>-<n>.tmp`
(git-ignored) so relative paths resolve; ones left by a killed run are removed by the next.
Passes, repeated until nothing changes or `--time` is up: comments and blank lines; whole
statements, top level first, then inside each block (ddmin); params and top-level `let`s
inlined; list and argument items; numbers made whole, one significant figure, then halved.

A multi-file design: the design is reduced first, then each file it still `include`s; the
reduced copy is written beside the original as `<name>.reduced.weave` and the design points
at it. Files brought in by `use` are not reduced. Write `-o` in the design's own folder so its
relative paths still hold.

Output: a summary line, what the result comes to, then the design:

    reduced corpus/runs/ho-opus/o-headphones.weave: 29 -> 6 lines, 1715 -> 213 chars (88% smaller), 275 builds in 19 s
    still: refused:E0904: E0904 stand.col_v: the fillet would leave a step where ...
    ---- smallest design ----

For a kernel refusal it also prints `same failure: E0520 fillet/junction-check/...` and writes
the reproduction into `--emit` (default `.ploceus-reduce/<design>/`, git-ignored): `repro.weave`,
the operands, `call.txt`, `failure.json` and `regression.rs` (a kernel test replaying it and
checking the signature); promote it with `replay <dir> --promote <name>`, which copies it to
`crates/ploceus-kernel/tests/fixtures/<name>/` (the folder `regression.rs` reads; every fixture
there is already replayed by `fixtures::every_fixture_replays_as_expected`).

Exit 0 when reduced (or nothing could go); 2 when the design does not show the problem to
begin with (`not reproduced: ... came to valid`) or on a usage error. When it stops at the
time limit it says so: run it again on its `-o` output.

Typical: `ploceus reduce d.weave --keep E0904 -o small.weave && ploceus explain small.weave`.
Measured (machine loaded): o-headphones E0904 29 -> 6 lines in 19-23 s; mf-desk.2 E0520
(multi-file) to a 1-line design and a 5-line part in 37 s; cross_hole_pin invalid 12 -> 4
lines in 13 s; designs whose builds take 4 s stop at the time limit about half as big.

### B-rep dumps and failure capture (ploceus_kernel::dump, ploceus_kernel::capture)

- `dump::save(&body) -> String`, `dump::load(&text) -> Result<Body, String>`: a lossless
  text form of a body (splines, sections, pcurves, tolerances, tags). Numbers read back to the
  same bits, so a loaded body behaves the same. A damaged file is an error, never a panic.
- `capture::start()` / `stop() -> Vec<Failure>`: while on, each failed public operation is
  kept with copies of its operands (`Failure { call, operands, error }`); `call.rust()` is the
  call as Rust, `call.replay(&bodies)` runs it again. Off by default (one atomic load per
  call); global to the process, so one capture at a time.

### corpus finder (ploceus corpus --codes, --only)

    ploceus corpus --codes                   # codes as manifest.tsv records them: instant, nothing built
    ploceus corpus --codes --only E0904      # every design expecting E0904, by file
    ploceus corpus --only E0520              # build the designs the manifest expects to give E0520
    ploceus corpus --only invalid            # ... or a status: invalid, timeout, refused, crashed
    ploceus corpus --only enclosure          # ... or a path or name containing the text
    ploceus corpus --codes --build [--only ...]   # build them, then the codes as they come out now

`--codes` prints one line per code (or status), most common first, with up to 8 names;
with `--only` it lists every design by its file, ready for `ploceus explain` or `ploceus reduce`:

    codes as recorded in corpus/manifest.tsv (3 designs; --build to build them now): 3 not valid
      E0520 (refused)        x3    corpus/runs/b6/h-edit-organizer.weave, corpus/runs/hb2-opus/h-edit-enclosure.weave, corpus/runs/mf-X/mf-desk.2/design.weave

With `--build` the exit status is the usual corpus one (1 when a design is broken, slow or
changed).

### bisect-design: which commit changed a design (tools/bisect-design.sh)

    tools/bisect-design.sh <design.weave> [--good <rev>] [--bad <rev>] [--grep <regex>] [--all]

Binary search for the first commit whose build of the design comes to the bad outcome. Each
step checks the commit out in its own worktree (`target/bisect/worktree`, never your checkout)
and builds `ploceus` with the iter profile into `target/bisect/target`, kept warm between steps
and runs. Outcomes: `ok`, `refused:<codes>`, `invalid`, `panic`, `timeout` (from `ploceus
classify`; older commits are read from `ploceus build`, which cannot see `invalid`). With
`--grep`, bad means the build's output matches the regex.

- `--bad` defaults to HEAD; `--good` to stepping back 1, 2, 4, 8 ... commits until the outcome
  differs. The search follows first parents and says when the commit found is a merge, with
  the command to search inside it (`--all`).
- The design (with its folder for a multi-file `design.weave`) is copied first, so a design
  newer than the commits still builds.
- Output: one line per commit tried, then `first bad commit: <sha> <subject>`, plus `or ...`
  lines for commits that did not build and so could be the first bad one too. Exit 0 found,
  1 no change between good and bad, 2 usage or setup error, or another search already
  running with the same state directory (one at a time: `BISECT_STATE=<dir>` for a second).
- Outcomes are cached by commit and design (all its files) in `target/bisect/outcomes.tsv`:
  a search cut short resumes when run again. The first run in a worktree builds from cold
  (about 6 min here), then a few minutes per step; a 4-commit search took 16.5 min with the
  machine loaded, 0.2 s again from the cache. Start it in the background if your shell
  calls time out, and run it again to collect the answer.
- `BISECT_STATE` (default `target/bisect`), `BUILD_TIMEOUT` (1800 s), `RUN_TIMEOUT` (300 s),
  `CARGO_BUILD_JOBS` (2). Clean up with `git worktree remove --force target/bisect/worktree`.

### Boolean classification: symmetry and consistency (fuzz_symmetry, PLOCEUS_CLASSIFY_CHECK)

    cargo run --profile iter -p ploceus-kernel --example fuzz_symmetry -- --seed 0x5e11 [--families near,pairs] [--n 1000] [--rotate] [--list]
    cargo run --profile iter -p ploceus-kernel --example fuzz_debug -- --seed 0xa001 --case near:1465 [--op union] [--swap] [--turn]
    PLOCEUS_CLASSIFY_CHECK=1 target/iter/examples/fuzz_debug --seed S --case family:i

- `fuzz_symmetry` runs every case's union and intersection as (a, b) and (b, a), with
  `--rotate` both turned about a tilted axis first, and prints per family: refused or failed in
  either order, asymmetric (one order refused, the other valid) and wrong (both valid, volumes
  more than 1e-4 apart; a feature boolean snaps the second operand, so a hair is expected).
  `--list` names each case that differs. Exit 1 when any is wrong or failed.
- `fuzz_debug --swap` swaps the operands, `--turn` turns both as `--rotate` does.
- The boolean settles a sliver's in/out class by the patch of sub-faces it joins across edges
  that do not touch the other body (`Fuse::settle`). `PLOCEUS_CLASSIFY_CHECK=1` checks every
  boolean that way and prints `classify: BUG: ...` where two clearly decided members of one
  patch disagree (a face split that lost a section upstream); `fuzz_nightly` and
  `fuzz_symmetry` print the count (`classification disagreements: N`).

## scripts/remote: run heavy work on the second machine

A second machine you can reach over ssh takes long runs, so this one stays responsive for
builds. Name it once per checkout: `git config ploceus.remote HOST` (or `$PLOCEUS_REMOTE`).

```bash
scripts/remote run -- scripts/check full                 # start, wait (100 s default), print, exit with its code
scripts/remote run --timeout 900 -- cargo test --profile iter -p ploceus-kernel
id=$(scripts/remote start --fetch corpus/out.tsv -- target/iter/ploceus corpus)   # long run in the background
scripts/remote wait "$id" --timeout 100                  # 124 = still running (it keeps going); call again
scripts/remote status                                    # jobs, queue, load, free disk
```

- It runs your checkout as it is, uncommitted edits included (a snapshot commit made in a
  throwaway index: your tree and index are not touched), or `--rev REV`.
- One job at a time (the remote has disk for one build cache); others queue. The cache stays
  warm, so a job after a small change rebuilds in seconds. Build first inside the command
  (`cargo build --profile iter -p ploceus-cli && target/iter/ploceus corpus`).
- Use it for: `scripts/check full`, whole-crate test runs, `ploceus corpus`, `ploceus sweep-all`,
  `fuzz_nightly` campaigns, metamorphic runs.

## The same results on every system

A design gives the same solid, to the last bit, on Linux, macOS and Windows, on Intel and Apple
processors. Two things break that, and neither shows on the machine it is written on:

- **The system's maths library.** `x.sin()`, `atan2`, `powf`, `ln` and their kin round their last
  bit differently on each system. Use `x.dsin()` and the rest from `ploceus_geom::math`
  (`tests/one_maths.rs` in ploceus-geom fails on the others). `+ - * / sqrt` are safe.
- **The order of a hash table.** Even with a fixed hasher it differs between x86 and ARM. Sort
  before looping where the order can reach a result, and break ties in a sort (`in_order` and
  `by_length` in `ploceus-sim/src/tetmesh.rs`).

No answer hangs on a clock: work is limited by steps, sizes and counts. What a cap on processor time
set from outside cuts short says so, and passes nothing.

## Recorded cases tell the truth: four outcomes, records, clusters

Every case kept on record (kernel fuzz regressions, known-failure lists, the corpus manifest,
STEP `.refuse` fixtures) says which of four outcomes it must come to: **must-succeed** (a
refusal fails the test), **must-refuse** (the result would break the solid model, such as
true zero thickness, or the request is wrong), **known-unsupported** (valid geometry not built
yet) or **known-defect** (a wrong result or an internal failure). A case that comes to anything
else fails, in either direction: a known defect that now builds must be recorded again.

- Kernel: `fuzzgen::Expect`, `run_recorded(cases, default, records)`; per-case records sit
  beside the lists (`FIXED_RECORDS` in `nightly_regressions.rs`, `RECORDS` in
  `fuzz_regressions.rs`), each with why. The known-defect lists run on every test run. A
  must-refuse operation must refuse for that reason (zero thickness, a gap under the
  tolerance): refusing because a contact cannot be settled makes it known-unsupported.
- Every boolean of a fuzz case is checked and recorded on its own (`check_ops`), and the
  volume identities are checked among the operations that succeeded.
- `fuzz_nightly --out corpus/refusals/fuzz.tsv`: every refused and failed operation as a
  failure record, merged into the file (refusals by signature, with a count).
- `ploceus cluster [sources]`: families of refusals and failures by signature, with a repro each.
- `ploceus dashboard`: the latest corpus, sweep and eval runs; exit 1 when a previously
  supported design or sweep point refuses (deterministic, separate from the 2-point rates).
- `PLOCEUS_CAPTURE_ATTEMPTS=<dir>`: `ploceus build`/`render`/`mcp` keep every build with an error,
  with its digest (the eval sets it to `corpus/attempts`).

## Metamorphic fuzz, workload families, limits and the OCCT differential

Four tools that look for wrong results and needless refusals the per-case checks cannot see.
All are long runs: send them to the second machine (`scripts/remote`), except the OCCT side
of the differential (OCCT is installed on this laptop only).

### Relations on every fuzz case (fuzz_nightly --relations)

`fuzz_nightly` runs each case again in forms whose answer follows from the case's own
(`crates/ploceus-kernel/tests/support/metamorph.rs`):

| relation | the variant | must give |
|---|---|---|
| `swap` | union(b, a), intersect(b, a) | the same result |
| `rigid` | both operands moved by an odd rotation and a translation (or quarter, half turns; `PLOCEUS_FUZZ_FRAME=k` picks one) | the result moved |
| `scale` | the case rebuilt with every length x0.5, x2 or x3.7 (not the near family: its gaps are set against absolute tolerances) | volume x k^3, area x k^2 |
| `self` | union(a, a), intersect(a, a), subtract(a, a) | a, a, empty |
| `nurbs` | both operands' analytic faces as exact NURBS (`as_splines`) | the same volumes |
| `threads` | built with one worker thread (`par::with_threads(1, ..)`) | exactly the same |
| `cache` | built with every result cache cold (`pair_cache::cold(..)`: pair cache, face integrals, interior points, section samples, modelled threads) | exactly the same |
| `order` | a blend's edges reversed and started from the middle of the list (a closed chain from another edge) | the same result |

What a relation finds, by class: `differs` (both valid, volumes apart by more than
2 x area x 1e-4 mm: one is wrong) and `failed` (the variant is invalid, a kernel-bug message,
a panic) are failures; `asymmetric` (one form builds, the other refuses), `drift` (volumes
apart within that resolution, an area changed at equal volume, a solid against empty where it
is a sliver at the tolerance) and `topology` (other face, edge or vertex counts) are
investigation cases. Each finding has a signature (relation, operation, class, message without
numbers) and a short tag (`mm-xxxxxxxx`). `--investigate file.tsv` appends every finding with
its signature and case, and prints each signature it had not seen before as `NEW`.

```sh
scripts/remote start --fetch target/mm -- sh -c 'mkdir -p target/mm && cargo build --release -p ploceus-kernel --example fuzz_nightly && target/release/examples/fuzz_nightly --ops 33000 --seed 0x3e7a1001 --investigate target/mm/inv.tsv --out target/mm/records.tsv > target/mm/run.txt'
target/iter/examples/fuzz_nightly --seed 0x3e7a1001 --case junction:964 --relations rigid   # replay one, with its findings
```

The second unseen seed (`--ops 11000 --seed 0x3e7a2002`, all relations) took 6 min there;
its failure-class findings are almost all in the exact NURBS form (blends past what fits fail
with kernel-bug messages where the analytic form refuses precisely; near-coincident spline
faces) plus placement-dependent results (`rigid`). `--relations none` runs the plain fuzz; `--relations swap,rigid` a subset. The default cap per
case grows from 30 s to 120 s with relations on. 33000 operations over the 11 families with
every relation took 18 min on the second machine.

### Blend and shell families (fuzz_nightly --families fillet,junction,seqblend,interrupted,shell)

`tests/support/blendgen.rs`: a base built from meaningful combinations and one operation on it.
`fillet`: an edge set whose available material is known in closed form, blended at 0.3-2 x that
limit (the tally is by size over limit). `junction`: every sharp edge at one vertex where 3-7
edges meet, of flush blocks and bosses on a grid. `seqblend`: filleting filleted geometry
(verticals then top at 0.5-1.5 x the first size, or the other way). `interrupted`: a tab's top
outline cut by a hole, notch, pocket or boss, blended all round (the E0904 case). `shell`: box,
cylinder, rounded box, ball, loft and spigot bodies, 0.1-1.02 x the thickness where walls
meet, against closed forms where there is one.

### Known failures and investigations

`crates/ploceus-kernel/tests/metamorphic_known.rs` keeps what the campaigns found: known failures
ignored until they pass (`cargo test --release -p ploceus-kernel metamorphic_known:: --
--ignored`; move a passing one to a regression test), and the asymmetric cases, which run in
CI: both forms must stay safe. CI-sized samples of every relation and family:
`cargo it -p ploceus-kernel metamorphic::` (about 10 s).

### Feature sequences (ploceus seqfuzz)

    ploceus seqfuzz [--seed S] [--n 200] [--out dir] [--jobs n] [--cap 30s] [--reduce 5] [--record] [--baseline]

Generates .weave programs of 3-20 operations (bosses, blocks, holes, pockets, notches, side
slots, patterns, a shell, fillets and chamfers on edge selections and lists, `fillet outside`)
and builds them through `ploceus classify` children, so real feature semantics run. Each
program has one parameter edit placed at a face transition (a hole reaching a side, two block
tops meeting, a pocket floor reaching the bottom, a block flush with a side), built at the
transition and 0.01 mm either side. Relations: `edit` (one of those three refusing while
another builds is asymmetric), `order` (a blend's selection list reversed), `cache` (the edit
built after the program in one process, rebuild cache warm, against cold: exactly equal;
`ploceus classify --after <file> --parts`). The builds run with `PLOCEUS_ROUND_BUDGET_S` at 0.6 x
the cap: with the default 5 s, `fillet outside` changes strategy when a machine is loaded,
and the same program gives another valid result from run to run. Every build must be valid or a registered refusal
with a fix; failures are reduced (`ploceus reduce`) to `<name>.reduced.weave` beside the
program. Counts can go to `corpus/history.tsv` (runner `seqfuzz`) with `--record`.

### Size limits per design (ploceus limits)

    ploceus limits [--only text] [--sample] [--jobs n] [--max-lines 4] [--steps 7] [--grow 32] [--out target/limits.tsv]

For each fillet, chamfer and shell line of the corpus designs that build, doubles that line's
size until it refuses, bisects to the limit, checks 1.5 x the limit still refuses, and classes
the limit by the refusal at it: `geometric` (the material runs out: a face only so wide, a
corner tighter, walls meeting, zero thickness; the size a fix line names is checked to build),
`kernel` (not built yet, a tolerance limit, an invalid body inside the blend, a timeout),
`non-monotonic`, `none` (builds at 32 x). The TSV has one line per feature; the summary lists
the kernel limits with the smallest margin over the size written first.

### OCCT differential (fuzz_nightly --occ, tools/occ_diff.py)

    fuzz_nightly --occ DIR --ops 3000 --seed S --families pairs,round,loft,near,splines,loftloft
    $PLOCEUS_OCC_PYTHON -I tools/occ_diff.py DIR [--fuzzy 1e-5] [--timeout 20]

The first writes every boolean case's operands as STEP with Ploceus's three results; the second
reads them with OpenCascade, runs Fuse, Common and Cut, checks validity and compares volumes,
per family: `agree`, `disagree`, `occt-wrong` (a disagreement where OCCT breaks the volume
identities Ploceus's results obey), `ploceus-only`, `occt-only` (Ploceus refused, OCCT built: a
refusal another kernel can do), `both-refuse`. OCCT is a test oracle only. Python 3.15 has
no OCP wheels, so make an environment for it with
`python3.13 -m venv /tmp/ocpvenv && /tmp/ocpvenv/bin/pip install cadquery-ocp`.

## Are the checks right? scripts/known-answers and scripts/against-calculix

Two ways to find a wrong answer that no one wrote a test for. Run both after a change to the solver
(`ploceus-sim`) or to how the evaluator sets a solve up (`ploceus-studies/src/sim`, `studies.rs`).

```bash
scripts/known-answers --n 6 --seed 1                 # random assemblies, each solved up to six times
scripts/known-answers --only strut --change "turned" # one kind, one change
scripts/against-calculix design.weave --bin target/iter/ploceus
```

`known-answers` makes random designs (bolted, pinned (tight and loose) and glued parts, bent levers, struts) and
changes each in a way whose effect is known: twice the load halves the safety, while turning it,
writing its lines in another order or putting a loose part beside it changes nothing. It says
nothing about whether the first answer is right, only that it hangs on something it must not. An
answer "not proven" counts too. A bolted design takes several minutes a solve.

`against-calculix` has [CalculiX](https://www.calculix.org) solve the same mesh with the same
supports and forces, and compares moves, stresses, buckling factors and frequencies. The solver
writes its input with `PLOCEUS_SIM_WRITE=<folder>`. It judges the equations and their solution, not
the mesh or how the design was read. For parts that press on each other CalculiX finds by itself what
touches and what slides; screws pull there with what they pull with here. That takes it 5 to 30 minutes a
mesh, and right where two round parts touch each program has its own facets, so there the difference is
only told. Ask CalculiX for buckling factors exactly (`*BUCKLE 2, 1e-8`): at its usual thousandth it
passed over the lowest one of a bent lever, and said 8,494 where it is 1,485.

## Tests for these tools

- `scripts/check`, `scripts/warm-worktree`: `python3 scripts/tests/test_dev_tools.py` (about a
  minute; builds throwaway workspaces under `target/dev-tools-test/`), also run by
  `cargo test -p ploceus-cli dev_tools::`.
- `scripts/dev`: `python3 scripts/test_dev.py` (fake cargo and ploceus, ~60 s), also run by
  `cargo test -p ploceus-cli dev_tool::`.
- `ploceus explain`, `ploceus reduce`, `ploceus corpus --codes/--only`: `cargo test -p ploceus-cli
  debug_tools::`; dumps and capture: the unit tests of `ploceus-blends` (`cargo test -p ploceus-blends --lib
  dump`).
