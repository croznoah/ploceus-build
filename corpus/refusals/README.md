# Refusal records

Failure records kept from long fuzz runs, so every refusal a run finds is kept, not only its
count: `fuzz_nightly --out corpus/refusals/fuzz.tsv` merges each run into the file (every
refused operation deduplicated by signature with a count, every failure case by case, each
with the command that replays it). `ploceus cluster` groups them, with the corpus, the sweep
and captured agent attempts, into families.

- `fuzz.tsv`: seeds 0x7a17e001 (12000 operations), 0x9e2c1221 and 0x51de2212 (6000 each),
  over pairs, round, loft, near, splines and loftloft (December 2026; the last two from the
  verifier's unseen-seed runs).
