# cc05-skateboard-rack

## Problems

A reviewer passed the design.

## Answer

1. **Problems, by message or doc**
- **`assembly_safety` skipped (the biggest one).** It solved with 2 rails (24,555 tets), then mostly stopped once I added two more parts. The message says "did not finish within its budget (4.1 s…)" and, in the same sentence, "a command here may use 90 s". It advises `fine: true`, but with that the budget was still 4.1 s. It should say what sets the budget, how to raise it, and which contacts or load cases cost the most.
- **The same check was unpredictable.** For near-identical scratch files, the top-arm knock solved while the bottom-arm knock was skipped. I couldn't tell which simplification would help.
- **W0740's fix weakens the test.** It offers "or add `fixed comb1.<feature>.<face>`… (quicker, as if the screws held that face rigidly)". I ended up doing that on comb2. The final file passes 2.67 for the knock, while the screwed joint gave about 1.3 in a scratch run. The digest should say "joint not checked" beside such a pass.
- **The fix text for a failed joint was generic.** "spread the load over more screws or a larger washer, thicken it round them, or add a rib" didn't say the cause was sideways bending over a 15 mm wide foot. I tried front bars, taller rails and deeper arms by guesswork.
- **W0730 in scratch files.** "too short: it does not reach the part behind" appeared only because I had left the wall out.

2. **Would a view or line have shown it?**
- Renders showed the geometry well, but not the weak joint. The `assembly_safety` detail did, with its point and peak stress. A stress picture of the joint would have been quicker to read; I didn't look for one.
- Nothing warned me about sideways loads. I added that case myself.

3. **Other confusing or missing things**
- The placement docs I searched didn't tell me which way an outline's second axis points when `along` is a slanted vector. I tried it and checked the render.
- `if` after `for` accepts only whole numbers "known before the build", so `if sx > 0` over `[-1, 1]` failed. The error's example (`i % 5`) didn't cover list values.
- `side(3)`, `side(7)` and `side(11)` depend on counting polygon edges by hand, so inserting a point would silently move a `fixed`.

4. **What I couldn't do**
- Say that a joint is glued, with a glue strength.
- Name polygon edges.
- Leave the boards out of one strength check. I made cut-down scratch copies instead.

5. **The single most useful change**
Make `assembly_safety` finish dependably on about five screwed parts: let me set its time and choose which parts it includes, and have it keep finished load cases when another runs out of time.
