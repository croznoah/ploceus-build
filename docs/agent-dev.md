# Developer tools for agents

One section per tool. Every tool prints failures first, exits with a predictable status, never
asks a question and never waits forever.

## dev: hot reload (scripts/dev)

Register the designs, tests and fuzz cases your change is about once. After each edit to the
kernel or evaluator, `scripts/dev wait` gives their new results: panda rebuilt with
`--profile iter` (incremental), each target rerun, and what changed since you last looked.
You never run cargo by hand, never sleep, and never read a wall of passing lines.

    scripts/dev add examples/column.panda corpus/new/hook.panda   # designs (any .panda path)
    scripts/dev add 'test:-p panda-kernel --test fillet edge'     # cargo test --profile iter <args>
    scripts/dev add fuzz:round:0x1234:17                           # fuzz_nightly --seed 0x1234 --case round:17
    scripts/dev watch          # start this worktree's daemon (idempotent; survives your shell)
    ... edit crates/panda-kernel/src/... ...
    scripts/dev wait           # block until results match the tree as it is now (100 s max); print them
    scripts/dev status         # last results now, without waiting (says if they are stale)
    scripts/dev status --full examples/column.panda   # the whole digest diff (or digest)
    scripts/dev run            # one rebuild + rerun in this process, no daemon
    scripts/dev list | rm <target> | log [N] | stop

What `wait` and `run` print, in this order:

    dev: run 7 at 18:21:39, rebuilt in 8.2 s, whole run 9.7 s
    BUILD FAILED (1 error); targets below are from the last good build:
      crates/panda-kernel/src/mesh.rs:96:9: error[E0425]: cannot find value `x` in this scope
    not ok:
      examples/a.panda: refused E0904, 1.2 s  [now refuses (was ok); new E0904]
        -part a (PLA): 40 x 30 x 5 mm ...            <- digest against its last clean build
        +error[E0904]: the round does not fit ...
      test:-p panda-kernel --test fillet edge: fail: 3 passed, 1 failed, 4.0 s  [now fails (was ok)]
        crates/panda-kernel/tests/fillet.rs:12:5: assertion failed: ok
    changed:
      examples/b.panda: ok, 2.1 s  [time 1.2 s -> 2.1 s (cpu 1.1 s -> 2.0 s)]
    unchanged: examples/c.panda ok, 38 ms; fuzz:round:0x1234:17 ok, 0.3 s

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
- Designs build with `PANDA_NO_HISTORY=1 PANDA_SIM_CACHE=off`, so a kernel change is never
  hidden by a cached FEA result or a recovery note. Up to 3 run at once (`DEV_JOBS`); tests
  run one at a time after them.
- Only what changed reruns: editing a design reruns that design alone (no cargo); editing
  anything under `crates/` or the cargo files rebuilds and reruns everything.
- Give tests a package and test file (`test:-p panda-eval --test fixes some_name`): a bare
  filter builds every test binary of the workspace (minutes for panda-eval's 64).
- The daemon polls (no inotify here; a poll of the ~500 files under crates/ costs 5-12 ms),
  debounces 0.3 s, and starts the build as soon as you save, so it builds while you are still
  thinking. An edit to crates/ while targets run abandons them and starts again (a build in progress is let finish: its incremental work is kept). It exits
  after 4 h without changes (`watch --idle SECS`) or when the worktree is gone.
- `wait` needs no `watch` first: if no daemon is running (never started, or a sandbox killed
  it) it starts one (exits after 15 idle minutes) and waits on it, so its timeout holds. If
  no daemon can start it does the run itself. A `dev run` and the daemon never build at once
  (a lock file). `dev stop` kills a build in progress; a cut-off build is not a result.
- The worktree is the one your shell is in (nearest folder with `Cargo.toml` and
  `crates/panda-cli`), whichever checkout's `scripts/dev` you run; each worktree has its own
  daemon and state.
- State is in `target/dev/` (`state.json`, `daemon.log`; delete the folder to start over).
  `CARGO_BUILD_JOBS` and the rest of your environment at `watch` time are the daemon's.
- Tests: `python3 scripts/test_dev.py` (fake cargo and panda, ~60 s), also run by
  `cargo test -p panda-cli --test dev_tool`.

Measured on this laptop (8 cores, load average 22-29 from other agents' builds the whole
time, `CARGO_BUILD_JOBS=2`), a one-line edit inside a kernel function body with three
registered designs (column, perforated_plate, shaft_bracket; 1.5-3.5 s to rerun together):

| | edit to result |
|---|---|
| before d342bf4: `cargo build --release` + 3 `panda build` by hand | ~60 s build alone (commit note) |
| `cargo build --profile iter` + 3 `panda build` by hand, sequential | 9.6, 11.4 s (37 s once) |
| `dev wait` right after the edit (daemon) | 10.4, 11.0, 14.4, 19.2 s |
| `dev wait` 5 s after the edit (the agent thinking) | 12.1, 14.8, 18.7, 23.7 s, of which waiting 7-19 s |
| re-measured by a verifier at load average 33-38: `dev wait` right after the edit | 32, 62, 30, 21 s |
| same time and load: `cargo build --profile iter` + 3 `panda build` by hand | 34, 32, 33, 25 s |
| verifier, load average 12-15: `dev wait` right after the edit | 11.6, 9.6, 7.9, 6.3 s |
| same time and load: by hand | 5.2, 7.4, 5.0 s |

So the daemon does not make rustc faster: it removes the cargo and sleep management, and
gains time only when the agent is still thinking while it builds. At load 12-15 an edit
gives results in 6-12 s, under the 15 s target; at load 33-38 it is 20-60 s, all rustc.
Nothing here was measured on a quiet machine. An edit made
while a build runs waits for that build to finish first (its incremental work is kept), so
a second quick edit can cost one extra build.

Under that load nearly all of it is rustc: panda-kernel 8-24 s, panda-eval alongside it,
then panda-cli compile + link 1.0-1.5 s; the daemon itself adds ~0.7 s (debounce and polls).
The first rebuild after a large change (a cold build, a `git checkout`) is slower: 25-65 s.
A fresh worktree's first build is cold: 6 min 38 s at 2 jobs under this load.

### Why not true hot code reload

Reloading panda-kernel/panda-eval as a dylib inside a long-running host (hot-lib-reloader,
or Dioxus subsecond's binary patching) was considered and not done:

- It would save only what comes after rustc: linking panda (a no-op-change rebuild of
  panda-cli, compile + link, measured 1.0-1.5 s) and starting the process (a 40 ms design
  builds in 40 ms end to end). The 8-24 s is rustc recompiling the edited crate and its
  dependents, which a reloader needs just the same.
- Nothing worth keeping survives a kernel change: the evaluator's rebuild cache is keyed on
  the design's text, not the kernel's code, so a reloaded kernel would serve stale parts;
  parsing a design takes milliseconds.
- Rust has no stable ABI: a changed struct layout, a `LazyLock`/`thread_local` cache or a
  trait object across the boundary breaks or silently misbehaves after a reload; subsecond
  needs its `dx` CLI and a dependency in the binary (neither installed, and installing
  software is out of scope here).
