# Refusal records

Failure records kept from long fuzz runs, so every refusal a run finds is kept, not only its
count: `fuzz_nightly --out corpus/refusals/fuzz.tsv` merges each run into the file (every
refused operation deduplicated by signature with a count, every failure case by case, each
with the command that replays it). `panda cluster` groups them, with the corpus, the sweep
and captured agent attempts, into families.

- `fuzz.tsv`: seed 0x7a17e001, 12000 operations over pairs, round, loft, near, splines and
  loftloft (December 2026).
