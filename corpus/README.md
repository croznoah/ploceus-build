# The Ploceus corpus

Over a thousand real parametric designs, built together to show that the kernel and the language
stay robust. A design either builds valid within its time budget, or it is a known failure on
record with its codes. Refusals are counted next to failures, so robustness never comes from
refusing more.

## What is in it

- `runs/`: the final designs agents wrote in `agent-eval/runs/*/` (Sonnet, Opus and others),
  deduplicated by content. A multi-file design is a folder with `design.weave` beside its
  `params.weave` and `parts/`. `tools/import_runs.py` adds new runs.
- `new/`: parametric designs written for the corpus to cover common printable objects
  (brackets, enclosures, hooks, clips, knobs, organizers, stands, adapters, gears, hinges and more).
  Each has `param … in lo..hi` ranges for the sweep.
- `physical/`: test coupons to print, with the digest's predictions (see `physical/README.md`).
- The examples (`examples/`) and the edit-task starts (`agent-eval/refs`, `agent-eval/refs2`)
  are listed in place, not copied.
- `manifest.tsv`: one line per design: name, path, source, its ranged params, what it is
  expected to come to (one of four outcomes, below), its time budget in ms and a note.
- `sweep_points.tsv`: per swept design, every sweep point built when it was recorded and what
  it came to (`ploceus sweep-all --record-points`). A point recorded valid must stay valid; a
  point never recorded is not presumed either way.
- `refusals/`: failure records kept from long fuzz runs (`fuzz_nightly --out
  corpus/refusals/fuzz.tsv`): every refused operation deduplicated by signature with a count,
  every failure case by case.
- `attempts/`: designs agents built with an error or refusal during eval runs (not only their
  final designs), once per distinct design, with the digest (`agent-eval/run.py --capture`).
- `ci_sample.txt`: the designs the test suite builds and sweeps (a fixed, CI-sized sample).
- `history.tsv`: refusal and failure rates over time (date, commit, runner, counts).

## Four outcomes

Every recorded case says what it must come to, and the run fails when it comes to anything
else (the kernel's recorded fuzz cases follow the same four, `fuzzgen::Expect`):

| expect | meaning | fails the run when it |
|---|---|---|
| `valid` | must succeed | refuses or fails (it was supported: deterministic, whatever the rates) |
| `refuse:E0514` | must refuse: the request is wrong, or the result would break the solid model (true zero thickness) | builds, or refuses with other codes |
| `unsupported:E0904` | valid geometry the kernel does not build yet | refuses with other codes or fails; listed as `fixed` when it builds |
| `defect:invalid` | a known wrong result or internal failure | changes; listed as `fixed` when it builds |

`--update` keeps a refusal's recorded kind; a new refusal is recorded `unsupported` when its
code is a kernel limit (`ploceus_eval::codes::KERNEL_LIMITS`), else `refuse`. Review new lines.

## Commands

    ploceus corpus                     # build every design, many at once; report against the manifest
    ploceus corpus --sample            # only the CI sample
    ploceus corpus --record            # also append the counts to history.tsv (not if refused% or failed% rose > 2 points; --accept-rise records a meant rise)
    ploceus corpus --baseline          # fail if refused% or failed% rose more than 2 points over history
    ploceus corpus --discover --update # add new designs on disk, re-record expect / budget / params
    ploceus corpus --only enclosure    # designs whose path or name contains the text

    ploceus sweep-all                  # every ranged param of every valid design, across its range
    ploceus sweep-all --sample --record
    ploceus sweep-all --record-points  # record which points build valid (corpus/sweep_points.tsv)
    ploceus corpus --fixes             # also try each refusal's fix lines (verified workarounds)

    ploceus dashboard                  # the latest runs in one report (exit 1 on a previously supported case refusing)
    ploceus cluster                    # refusals and failures from every source, grouped by signature

`ploceus corpus` and `ploceus sweep-all` write every build to `target/validation/<runner>-<scope>.tsv`
(`--results file`). `ploceus dashboard` reads the newest ones, the newest agent eval
`results.json` and `attempts/`, and reports first-attempt build success, successes by feature
family, correct refusals, unsupported valid geometry, internal failures, partial results
(W0524 edges left sharp), verified workarounds, and every previously supported design or sweep
point that now refuses or fails (exit 1: deterministic, apart from the 2-point allowance on
rates). `ploceus cluster [sources]` groups refusals and failures from record files, results files,
the manifest and attempt folders by signature (operation, stage, surface kinds, geometry class)
and prints each family's count and one case to reproduce.

`ploceus corpus` builds each design in its own process (`ploceus classify`), one thread each,
cold (no rebuild history, no simulation cache), with a hard cap on time. Every build comes to:

| status | meaning | counted as |
|---|---|---|
| valid | built, every made part a valid solid with a valid mesh, no errors | valid |
| refused | errors, each with a registered code and a fix line | refused |
| unexplained | an error with no fix line or an unregistered code | failed |
| invalid | a solid that is not valid (E0598) or a mesh export would refuse | failed |
| empty | no error, and no made part has a body | failed |
| crashed | the build process panicked or died | failed |
| timeout | a feature ran out of its time budget (E0597), or the process hit the cap | timeout |

A design that does not come out as its manifest line expects is built again alone: a line that
keeps to a wall-clock budget (`fillet outside`) can run out only because other builds share the
processor. Such designs are listed as load-sensitive.

The exit status is 1 when a design expected valid is not, is over its budget, or a known failure
changed (another status or other codes). A known failure that now builds valid is listed as
`fixed`: run `--update` to record it.

The sweep varies each param alone (its ends and halfway to each), then all low, all high and three
mixed points, at most 40 builds per design. A param whose default and ends are whole numbers only
takes whole values. Its target is at least 99% valid with no failures; every refusal is printed
with its code and fix line.

## Budgets

A design's budget is twice its cold one-thread build time plus 100 ms, at least 1 s. The time is
the build's CPU time in its process, which other programs on the machine hardly change. The report
lists designs over 3 s, the limit for heavy designs: those are speed work still to do, not
something the budget hides.
