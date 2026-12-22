# Contributing

Bug reports are the most useful thing you can send, above all designs that should build and do
not. Please include the `.weave` file, what `ploceus build` printed, and your system. `ploceus
reduce design.weave --keep E0520` cuts a design down to the few lines that still show an error.

## Changing the code

```sh
scripts/check quick     # tests for what you changed
scripts/check full      # everything; run it before a pull request
cd ui && cargo test     # the app
```

`scripts/check` needs Linux or macOS and Python 3. On Windows use `cargo test --release`; a few
tests with time limits can fail there when every core is busy, so run those again on their own.

- A fix comes with a test that fails without it.
- A solid is right or it is refused with a reason. Never return a wrong one.
- Results must be the same on every system: use `ploceus_geom::math` for sines and powers, and
  sort before looping over a hash table. See "The same results on every system" in
  [docs/agent-dev.md](docs/agent-dev.md), which also describes the debugging tools.
- Keep comments short, about why rather than what.

By contributing you agree that your work is under the [MIT license](LICENSE).
