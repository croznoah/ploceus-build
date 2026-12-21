# Physical test coupons

The digest predicts how printed parts behave: which fit class a hole gives, whether a snap hook
cracks, how far a loaded hook bends, which overhangs and bridges need support. These coupons
let you check those predictions on a real printer. An agent cannot print. Everything else is
ready for you: the designs, the predictions, a results format and a command that compares the two.

## What is here

| Coupon | Tests | Print |
|---|---|---|
| `fits_04.weave` | press, snug, slide and loose holes for an 8 mm peg, 0.4 mm nozzle | PETG, plate flat, peg upright |
| `fits_06.weave` | the same with a 0.6 mm nozzle (bigger clearances) | PETG, 0.6 mm nozzle, 0.3 mm layers |
| `snap_coupon.weave` | a stiff snap hook printed across the layers: predicted to **crack** | PETG, lid upside down |
| `snap_gentle.weave` | a longer, shallower hook: predicted to survive | PETG, lid upside down |
| `hinge_coupon.weave` | a two-layer living hinge folded 180 degrees | PETG, flat |
| `hook_load.weave` | an 80 mm cantilever with 5 N (510 g) on it: deflection, strength, creep | PLA, as modelled, support under the arm |
| `overhangs.weave` | ledges at 30, 45 and 60 degrees; bridges of 10, 30 and 60 mm | PLA, no supports |

`predictions.tsv` lists every prediction: the coupon, an id, the predicted value (when there is
a number), the predicted outcome, how to test it, and what the digest said. Comments starting
`// test:` in each coupon say how to test the line below them.

## Procedure

1. Print each coupon as its header comment says. Use the nozzle, layer height and material in
   its `printer { }` line. If you print with something else, change that line first and run
   `ploceus physical predict --write`, so the predictions are for what you printed.
2. Test each line of `predictions.tsv` whose outcome is not `-`, as its `test` column says.
3. Log what you saw in a results file, one line per test, tab separated (copy
   `results.example.tsv`):

       date        coupon     id                                         observed  note
       2027-01-10  fits_04    fit plate.slide                             slide     turns freely
       2027-01-10  hook_load  check deflection(hook, at: hook.arm.top) <= 8 mm   6.1 mm    510 g, 1 min

   `observed` is a number with its unit when the prediction has a value (a deflection in mm, a
   strain), else a word: `press`, `snug`, `slide`, `loose`; `pass` / `fail` (also `held`,
   `cracked`, `broke`); `no support` / `support` (also `clean`, `sagged`). Copy the `coupon` and
   `id` columns from `predictions.tsv` exactly. A number in another unit of the same kind is
   converted (`0.6 cm`, `0.24 in` against mm; `1.9%` against a strain of 0.018); one in a unit
   that cannot be (`6 N` against mm) is reported `unknown`, and so is a line with fewer than four
   tab-separated fields (both count against `--strict`).
4. Compare:

       ploceus physical compare corpus/physical/results.tsv          # report
       ploceus physical compare corpus/physical/results.tsv --strict # exit 1 on any disagreement
       ploceus physical compare … --tol 0.2                          # numbers within 20% (default 30%)

   Each line says `agree`, `DISAGREE` or `unknown` (no such prediction, or a fact that is not
   compared), then a summary: how many agree, and how many testable predictions are logged.
5. A disagreement is a finding: open the coupon, read the digest line it came from (the last
   column of `predictions.tsv`), and fix the model behind it (fit allowances in the printer
   settings, material limits, the beam model, the overhang rule). Then re-record the
   predictions (`ploceus physical predict --write`) and print again.

`ploceus physical check` (run by the test suite) fails when a code change alters any prediction,
so logged results are never silently compared against different predictions.
