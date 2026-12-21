# Developer tools for agents

One section per tool. Every tool prints failures first, exits with a predictable status, never
asks a question and never waits forever.

Build the tools with the iter profile (`cargo build --profile iter -p panda-cli`, then
`target/iter/panda ...`); they need no other setup. Options may come before or after the
file; an unknown option, an option without its value or a second file is a usage error
(exit 2), never silently ignored.

## explain: why a feature refuses (panda explain)

    panda explain <file.panda> [--feature part.feature] [--out dir] [--radius mm] [--no-render] [--time 120s]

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
            use panda_kernel::*;
            let load = |p: &str| dump::load(&std::fs::read_to_string(p).unwrap()).unwrap();
            let b = load("/abs/path/.panda-explain/design.box.tab_top/box_tab_top-b.brep");
            let r = blend_sized(&b, &[EdgeId(135), ...], BlendKind::Chamfer, Size::constant(0.6), "tab_top");
            let b = r.unwrap_or_else(|e| panic!("{e}"));
            assert!(check(&b).is_valid(), "{:?}", check(&b).problems);
        }

   For a broken mesh the test asserts `validate_mesh` on the dumped part.
7. `pictures:` `overview.png` (four views, faces involved in orange) and `close.png`
   (zoomed on the failure point, marked by a small grey cube).

Files go to `.panda-explain/<design>.<part.feature>/` (git-ignored) unless `--out`. Exit 0
when it explained something (or `nothing to explain` for a clean build); 1 when the build
panicked (it prints the panic and the kernel failures before it) or ran past `--time`; 2 on
a usage error or a `--feature` with no error.

For a refusal you must fix in the kernel: paste the test into an existing file under
`crates/panda-kernel/tests/` and iterate on it: each run replays only the failing call
(15-135 ms for most corpus refusals instead of a 1-4 s design build; 3.9 s for organizer,
whose blend is itself the slow part) and its output is the kernel error alone. Rebuilding
after a kernel edit takes about as long for the test as for `panda` (10-16 s each here). To commit it, move the `.brep` files under
`crates/panda-kernel/tests/data/` and load them with
`concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/...")`.

Kept: the outermost failure of `boolean`, `feature_boolean`, `blend_sized` (and `blend`),
`shell_varied` (and `shell`) and `rest_of_outline`. A refusal from extrude, sweep, revolve,
offset, draft or full round shows as an evaluator refusal with the part before it.

## reduce: the smallest design that still fails (panda reduce)

    panda reduce <file.panda> --keep <what> [--loose] [-o out.panda] [--time 60s] [--jobs n] [--cap 20s]

`--keep` is the problem that must stay:

- a code (`E0520`): by default with the same message and fix line, numbers aside, so it does
  not wander off to another refusal with that code; `--loose` takes any message;
- `panic`: a panic at the same `file.rs:line`;
- `invalid`: a part's solid or mesh is broken (what `panda corpus` counts as invalid);
- `timeout`: the build runs past `--cap` (default 20 s here; give a long `--time`, e.g. 10m);
- anything else: a regular expression on the digest and the first refusal
  (`--keep 'pass through each other.*cross'`).

Each try is a `panda classify` child (a panic or hang is a result), `--jobs` at once (default
half the cores, at most 4), capped at 3 x the first build's time (5..60 s) or `--cap`. A child
also stops itself 5 s after its cap, so killing `reduce` (a shell call that timed out) leaves
no build running. Tries are written beside the design as `.panda-reduce-<pid>-<n>.tmp`
(git-ignored) so relative paths resolve; ones left by a killed run are removed by the next.
Passes, repeated until nothing changes or `--time` is up: comments and blank lines; whole
statements, top level first, then inside each block (ddmin); params and top-level `let`s
inlined; list and argument items; numbers made whole, one significant figure, then halved.

A multi-file design: the design is reduced first, then each file it still `include`s; the
reduced copy is written beside the original as `<name>.reduced.panda` and the design points
at it. Files brought in by `use` are not reduced. Write `-o` in the design's own folder so its
relative paths still hold.

Output: a summary line, what the result comes to, then the design:

    reduced corpus/runs/ho-opus/o-headphones.panda: 29 -> 6 lines, 1715 -> 213 chars (88% smaller), 275 builds in 19 s
    still: refused:E0904: E0904 stand.col_v: the fillet would leave a step where ...
    ---- smallest design ----

Exit 0 when reduced (or nothing could go); 2 when the design does not show the problem to
begin with (`not reproduced: ... came to valid`) or on a usage error. When it stops at the
time limit it says so: run it again on its `-o` output.

Typical: `panda reduce d.panda --keep E0904 -o small.panda && panda explain small.panda`.
Measured (machine loaded): o-headphones E0904 29 -> 6 lines in 19-23 s; mf-desk.2 E0520
(multi-file) to a 1-line design and a 5-line part in 37 s; cross_hole_pin invalid 12 -> 4
lines in 13 s; designs whose builds take 4 s stop at the time limit about half as big.

## B-rep dumps and failure capture (panda_kernel::dump, panda_kernel::capture)

- `dump::save(&body) -> String`, `dump::load(&text) -> Result<Body, String>`: a lossless
  text form of a body (splines, sections, pcurves, tolerances, tags). Numbers read back to the
  same bits, so a loaded body behaves the same. A damaged file is an error, never a panic.
- `capture::start()` / `stop() -> Vec<Failure>`: while on, each failed public operation is
  kept with copies of its operands (`Failure { call, operands, error }`); `call.rust()` is the
  call as Rust, `call.replay(&bodies)` runs it again. Off by default (one atomic load per
  call); global to the process, so one capture at a time.

## corpus finder (panda corpus --codes, --only)

    panda corpus --codes                   # codes as manifest.tsv records them: instant, nothing built
    panda corpus --codes --only E0904      # every design expecting E0904, by file
    panda corpus --only E0520              # build the designs the manifest expects to give E0520
    panda corpus --only invalid            # ... or a status: invalid, timeout, refused, crashed
    panda corpus --only enclosure          # ... or a path or name containing the text
    panda corpus --codes --build [--only ...]   # build them, then the codes as they come out now

`--codes` prints one line per code (or status), most common first, with up to 8 names;
with `--only` it lists every design by its file, ready for `panda explain` or `panda reduce`:

    codes as recorded in corpus/manifest.tsv (3 designs; --build to build them now): 3 not valid
      E0520 (refused)        x3    corpus/runs/b6/h-edit-organizer.panda, corpus/runs/hb2-opus/h-edit-enclosure.panda, corpus/runs/mf-X/mf-desk.2/design.panda

With `--build` the exit status is the usual corpus one (1 when a design is broken, slow or
changed).

## bisect-design: which commit changed a design (tools/bisect-design.sh)

    tools/bisect-design.sh <design.panda> [--good <rev>] [--bad <rev>] [--grep <regex>] [--all]

Binary search for the first commit whose build of the design comes to the bad outcome. Each
step checks the commit out in its own worktree (`target/bisect/worktree`, never your checkout)
and builds `panda` with the iter profile into `target/bisect/target`, kept warm between steps
and runs. Outcomes: `ok`, `refused:<codes>`, `invalid`, `panic`, `timeout` (from `panda
classify`; older commits are read from `panda build`, which cannot see `invalid`). With
`--grep`, bad means the build's output matches the regex.

- `--bad` defaults to HEAD; `--good` to stepping back 1, 2, 4, 8 ... commits until the outcome
  differs. The search follows first parents and says when the commit found is a merge, with
  the command to search inside it (`--all`).
- The design (with its folder for a multi-file `design.panda`) is copied first, so a design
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
