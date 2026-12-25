# y11-cuckoo

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages should have said**

- **`if` inside a function.** I wrote `let ease(u) = if … else (1 - cos(180 * u)) / 2` and used it as `turn_r(a) + sp`. The `+ sp` ended up inside the `else` branch, so the function body seems to be pasted in without brackets.
  - The errors pointed elsewhere: "no angle has a sine of 1.45" and "the spline through these points crosses itself near [7.0, 17.6]". The second one's fix, "move the points apart", was wrong for this cause.
  - A function's result should be bracketed. Failing that, the E0315 error should show the expanded expression and the input value. The params doc shows `if` "anywhere a value goes" with no warning.
- **`along -z depth 10`.** E0106 was clear and its fix worked. This was my slip.
- **`chamfer slots.opening.edges` (E0532).** The message lists general reasons. It should say which faces the cut really meets, here `bar.top` and `bar.bottom`, because the cutter started below the bar and its `opening` was in the air.
- **`edges(disc.bottom, bore)` (E0532).** The groove's island had taken over that face. The W0755 warning beside it already named `bird_i.bottom`, so E0532 could have named it too.
- **Steel rod with `made: cut` (W0769).** I got "cut from sheet… it warps or burns away" for every rod. It should say "for a round bar cut to length, write `made: machined`". I guessed that fix.

**2. Would a view or digest line have shown it?**

- For the `if` bug, only the scratch file of `check width(q) >= …` lines showed it, because the check prints the expanded formula. A digest line with the value of each `let`, or a small table for a function, would have shown it at once. I found no such command, though I did not search all the docs for one.
- The cam section views (`--section x=5`, `x=13`) were good proof that the grooves were right, but only after the fix.

**3. Other confusing or missing things**

- The motion note says "`bird_lever` following in steps, 0° a turn" for a part that swings 34°. "Back where it started after a turn; ranges 0° to 34.4°" would be clearer.
- `follows … steps` only prescribes a motion. The docs do not say that nothing checks that the cam groove really drives the follower. I relied on the parts not colliding with 0.2 mm of play each side.
- `cam shaft` is described as lifted by "the cam's outline". I found no mention of grooved cams or swinging followers in what I read, but I did not open the mechanisms topic, only searched it for "cam".
- `stays_upright(base)` tested the 60 g base alone, not the whole house. It passed, but says little about the finished box, and I did not point that out in my reply.

**4. What I wanted to write but could not**

- A cam groove made from a motion table and a follower on a lever. I worked out the path and its sideways offsets by hand, about 20 lines.
- A closed `stroke`, or `grow:` on a spline. The docs say `grow` does not work for splines, and I did not try a closed stroke.
- A way to print a value without a dummy part and a check.

**5. The one change that would help most**

Bracket function results, so an `if` in a function cannot swallow what follows the call. It was the only problem that gave wrong geometry with misleading errors. After that, a built-in grooved cam made from a motion table would save the most work.
