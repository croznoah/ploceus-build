# Developer tools for agents

One section per tool. Every tool prints failures first, exits with a predictable status, never
asks a question and never waits forever.

Build the tools with the iter profile (`cargo build --profile iter -p panda-cli`, then
`target/iter/panda ...`); they need no other setup.

## explain: why a feature refuses (panda explain)

    panda explain <file.panda> [--feature part.feature] [--out dir] [--radius mm] [--no-render]

Builds the design with the kernel keeping every failed operation and its operands, then, for
the feature asked for (default: the first error; with no error, the first part whose mesh is
broken), prints in this order:

1. the error as the build reports it (code, line, fix), and the other errors' paths;
2. `== inputs`: the part's features with their status, summary and box (`>>` marks this one),
   and the params used on its line with their values;
3. `== kernel`: the kernel call that failed, as Rust (`blend_sized(&b, &[EdgeId(3)],
   BlendKind::Fillet, Size::constant(1.5), "r")`), its error and hint, other places the same
   pass failed, and how many other kernel failures the build had (retries and fallbacks).
   When no kernel call failed, it says the evaluator refused on its own (the message and fix
   come from panda-eval) and the operand is the part as built before the line;
4. `failure point`: from the message `(x, y, z)`, else the blend's failed spot, else the
   first edge given, else the feature's box; and the radius looked in (`--radius`, default
   3 x the blend size or wall, 3..20 mm);
5. `== operand <name>`: each body's size, counts and validity, then the faces (index, tag,
   distance, surface type and parameters), edges (curve, length, vertices, faces; `*` = an
   edge the operation was given) and vertices within the radius, nearest first;
6. `== reproduce`: the operands written as B-rep dumps, read back and the operation run again
   on them (`fails the same way in 16 ms`, or that it fails differently / succeeds, meaning
   the failure needs state the dump does not carry), and a kernel test that loads them:

        #[test]
        fn repro_stand_col_v() {
            use panda_kernel::*;
            let load = |p: &str| dump::load(&std::fs::read_to_string(p).unwrap()).unwrap();
            let b = load("/abs/path/.panda-explain/o-headphones.stand.col_v/stand_col_v-b.brep");
            let r = blend_sized(&b, &[EdgeId(28), EdgeId(30), EdgeId(31), EdgeId(33)], BlendKind::Fillet, Size::constant(5.0), "col_v");
            // Today it fails: "the fillet would leave a step where ..."
            let b = r.unwrap_or_else(|e| panic!("{e}"));
            assert!(check(&b).is_valid(), "{:?}", check(&b).problems);
        }

   For a broken mesh the test tessellates the dumped part and asserts `validate_mesh` passes.
7. `pictures:` `overview.png` (the operands, four views, the faces involved orange) and
   `close.png` (zoomed on the failure point, which is the centre of both views).

Files go to `.panda-explain/<design>.<part.feature>/` (git-ignored) unless `--out`. Exit 0
when it explained something, 0 with `nothing to explain` when the design builds clean, 2 on a
usage error or a `--feature` with no error.

Use it as the first step on any refusal you are asked to fix in the kernel: paste the test
into an existing file under `crates/panda-kernel/tests/` (a new test file is a new binary
that links the whole kernel: slower to build), and iterate on that test, not on
`panda build` (the test does not rebuild panda-eval or panda-cli). To commit the test, move
the `.brep` files under `crates/panda-kernel/tests/data/` and load them with
`concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/...")`.

Only the outermost failure of each public operation is kept, on the thread it ran on:
`boolean`, `feature_boolean`, `blend_sized` (and `blend`), `shell_varied` (and `shell`) and
`rest_of_outline`. A refusal from another kernel call (extrude, sweep, revolve, offset,
draft, full round) shows as an evaluator refusal with the part before it.

## reduce: the smallest design that still fails (panda reduce)

    panda reduce <file.panda> --keep <what> [--loose] [-o out.panda] [--time 60s] [--jobs n] [--cap 20s]

`--keep` is the problem that must stay:

- a code: `E0520` (an error or warning code). By default its message and fix line must stay
  the same too, numbers aside (`the result would have zero thickness along an edge near
  (#, #, #) | there, `body` and `pocket` are less than # mm apart ...`), so it does not wander
  off to another refusal with the same code (a tiny box too small for its fillet); `--loose`
  takes any message with the code.
- `panic`: the build panics at the same `file.rs:line` as the original.
- `invalid`: a part's solid or mesh is broken (what `panda corpus` counts as invalid).
- `timeout`: the build runs past the cap.
- anything else is a regular expression matched against the digest and the first refusal
  (`--keep 'E0520 organizer.r'`, `--keep 'pass through each other.*cross'`).

Each try builds in its own `panda classify` process (a panic or hang is a result, not the end
of the run), `--jobs` at once (default half the cores, at most 4), each capped at 3 x the
original build's time (5..60 s, `--cap`). The tries are written beside the design as
`.panda-reduce-<pid>-<n>.tmp` (so `use`d files resolve) and removed. Passes, repeated until
nothing changes or `--time` is up: comments and blank lines; whole statements top level first
(parts, params, checks, blocks), then the lines inside each block (ddmin); params and
top-level `let`s inlined; items of lists and arguments; numbers made whole, one significant
figure, then halved.

Output: a summary line first, then what the result comes to, then the design:

    reduced corpus/runs/ho-opus/o-headphones.panda: 29 -> 7 lines, 1715 -> 255 chars (85% smaller), 292 builds in 20 s
    still: refused:E0904: E0904 stand.col_v: the fillet would leave a step where ...
    ---- smallest design ----
    part stand material PETG {
      ...

Exit 0 when reduced (or nothing could go), 2 when the design does not show the problem to
begin with (`not reproduced: ... came to valid`) or on a usage error. If it stops at the
time limit it says so: run it again on its output (`-o`). Only the file given is reduced, not
the files a multi-file design uses.

A multi-file design: the design file is reduced first, then each file it still `include`s,
in place: the reduced copy is written beside the original as `<name>.reduced.panda` (so its own
`use "../params.panda"` still resolves) and the design points at it. Files brought in by `use`
are not reduced. Write `-o` in the design's own folder so its relative paths still hold.

Typical: `panda reduce d.panda --keep E0904 -o small.panda && panda explain small.panda`.

Measured on the corpus refusals (3 jobs, machine loaded): `o-headphones` E0904 29 -> 6 lines in
23 s (343 builds); `mf-desk.2` E0520 (a multi-file design) 18 lines + an included part -> a
one-line design and a 5-line part in 37 s; `cross_hole_pin` invalid 12 -> 4 lines in 13 s;
`kettle` invalid 13 -> 4 lines in 94 s (time limit); `h-edit-organizer` E0520 (4 s builds)
20 -> 9 lines in 120 s (time limit).

## B-rep dumps and failure capture (panda_kernel::dump, panda_kernel::capture)

- `panda_kernel::dump::save(&body) -> String` and `dump::load(&text) -> Result<Body, String>`:
  a lossless text form of a body (surfaces including splines and their extensions, curves
  including sections, pcurves with their tracks, tolerances, tags and merged tags). Numbers
  read back to the same bits, so a loaded body is the same body: the same volume, mesh and
  kernel behaviour. A damaged file is an error naming the token, never a panic. Use it to keep
  a kernel regression test that does not go through the language.
- `panda_kernel::capture::start()` / `stop() -> Vec<Failure>`: while on, each failed public
  operation is kept with copies of its operands and its arguments (`Failure { call, operands,
  error }`); `call.rust()` is the call as Rust, `call.replay(&bodies)` runs it again. Off by
  default; when off it costs one atomic load per call, and when on it costs nothing until an
  operation fails.

## corpus finder (panda corpus --codes, --only)

    panda corpus --codes                   # codes as manifest.tsv records them: instant, nothing built
    panda corpus --codes --only E0904      # just the designs expecting E0904
    panda corpus --only E0520              # build the designs the manifest expects to give E0520
    panda corpus --only invalid            # ... or a status: invalid, timeout, refused, crashed
    panda corpus --only enclosure          # ... or a path or name containing the text
    panda corpus --codes --build [--only ...]   # build them, then the codes as they come out now

`--codes` prints one line per code (or status, for failures without one), most common
first, with up to 8 design names (`--only <code>` lists the rest):

    codes as recorded in corpus/manifest.tsv (1024 designs; --build to build them now): 20 not valid
      E0904 (refused)        x11   runs/fi1/x-split-edit, runs/fi2/x-split-edit, ... (+3 more: --only E0904 lists them)
      invalid                x4    new/cross_hole_pin, runs/bench1-F/kettle, runs/nb24/n-vibe-succulent, runs/opus1-F/ray

The names are corpus names; the file is the `path` column of `corpus/manifest.tsv`
(`grep runs/x5/x-hook corpus/manifest.tsv`). The exit status with `--build` is the usual
corpus one (1 when a design is broken, slow or changed).

## bisect-design: which commit changed a design (tools/bisect-design.sh)

    tools/bisect-design.sh <design.panda> [--good <rev>] [--bad <rev>] [--grep <regex>] [--all]

Binary search for the first commit whose build of the design comes to the bad outcome. Each
step checks the commit out in a worktree of its own (`target/bisect/worktree`, never your
checkout) and builds `panda` there with the iter profile into a target directory kept warm
between steps and runs (`target/bisect/target`). Outcomes: `ok`, `refused:<codes>`,
`invalid`, `panic`, `timeout` (from `panda classify`; commits from before it existed are
read from `panda build`, which cannot see `invalid`). With `--grep`, bad means the build's
output (digest and stderr) matches the regex: for a changed message or a warning.

- `--bad` defaults to HEAD; `--good` defaults to stepping back 1, 2, 4, 8 ... commits until the
  outcome differs. The search follows first parents (a merge is one step) and says when the
  commit found is a merge, with the command to search inside it (`--all`).
- The design is copied first (its folder too for a multi-file `design.panda`), so a design
  newer than the commits searched still builds there.
- Each line is a commit tried; the last is `first bad commit: <sha> <subject>`. Exit 0 found,
  1 no change between good and bad, 2 usage or setup error (a bad commit that does not build).
- Commits that do not build are skipped. Each outcome is cached by commit and design in
  `target/bisect/outcomes.tsv`: a search cut short (a shell call that timed out) resumes where
  it stopped when run again. Allow a few minutes per step (an incremental iter build of the
  commits in between); the first run builds the bisect target from cold. Measured here, with
  the machine loaded (load average 35 on 8 cores): a 4-commit search (6 outcomes, 3 builds,
  one of them cold) took 16.5 min; run again, 0.2 s from the cache. Start it with the shell
  tool's background option if your calls time out, and run it again to collect the answer.
- `BISECT_STATE` (default `target/bisect`), `BUILD_TIMEOUT` (1800 s), `RUN_TIMEOUT` (300 s),
  `CARGO_BUILD_JOBS` (2). Clean up with `git worktree remove --force target/bisect/worktree`.
