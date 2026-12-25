# t02-shim-wedge

## Problems

A reviewer passed the design.

## Answer

1. **There was one build error, E0303, on `for k in 0..n {`.**
   - I had written `let n = floor((length - first - 6) / pitch)`. The message said the count must be "whole numbers known before the build" and suggested "the name of a `let` or `param` that is one number (`let n = 8`)". `n` already was a `let` that gives one number, so the fix didn't tell me what was wrong.
   - My guess is that a `let` calculated from params isn't accepted there, but I didn't test that. If so, it should say: "`n` is calculated from `length` and `pitch`; a `for` that makes features needs a plain number. For copies, use `at [for k in 0..n: {…}]`, which accepts calculated counts."
   - That list form worked with the same `n`, so the two kinds of `for` seem to follow different rules. The quick reference doesn't mention this.

2. **No render or digest line would have helped with that error**, because nothing was built. Once it built, the front view, the section and the `x17` in the `grooves` line confirmed the ribs.

3. **Other things that were confusing or missing:**
   - The quick reference shows `for i in 1..8` only with literal numbers, and doesn't say what a range may contain.
   - The digest shortened `wedge2` to "the same as `wedge1`", but still printed all six checks for each of the four wedges.
   - The strength guidance didn't fit well. It asks for loads on "every part that carries weight", but doesn't say what to do for a squashy TPU wedge that works by friction. I skipped the load check. My reply said grip and squash were untested, but not that I had left out a recommended check.
   - I didn't open the topic docs, so some of this may be explained there.

4. **What I couldn't write:** a feature loop whose count follows the params. I would also have liked a direct way to say "ribs along this sloped face at this pitch"; I calculated the slope positions by hand. There may be a way to do that which I didn't look for.

5. **Most useful single change:** let `for` ranges accept any whole number calculated from params. If that isn't possible, have E0303 name the cause and show the `at [for …]` form.
