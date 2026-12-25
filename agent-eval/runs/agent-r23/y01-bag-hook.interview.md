# y01-bag-hook

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit**
   - **`r:` list in `stroke`:** I wrote `r: [0, r_mid, r_mid]` and got "expected a length, got a list". The docs do cover this ("`[x, y, r]` sets one"), but I had only read search hits before writing. The error should say: "for one bend, write the radius in its point: `[x, y, r]`".
   - **Text after a `check`:** I wrote `check x_bag < -5 "bag hangs…"` and got E0102, "put each feature or item on its own line". That's the wrong advice. It should say "a check takes no label; use a `//` comment". Loads, joints and `accept` do have trailing strings, so I guessed checks did too.
   - **Deflection hint:** at 13 mm it said "about 1.06× deeper". I went to 14 mm (1.08×) and still failed, at 3.08 mm. The hint should include a margin, or say that depth must grow along the whole bent path and that moving the band's middle line lengthens the lever arm.
   - **`sweep`:** it printed "pass" for every size, though the design was failing its deflection check at the default size. It should say "built; checks not evaluated", or list the failed checks. I didn't rerun it with `--require`, so the size range was never shown to meet the strength limits.

2. **Would a view have shown them?** Not the two syntax errors. The digest's FAIL line showed the deflection clearly. For `sweep`, a failed-check count on each line would have helped.

3. **Other confusing points**
   - "sharp outside edges running into the rounds on `hook`: 2" doesn't say whether to act.
   - The drop note says the desk "does not stay". It suggests `fixed`, which worked, but I found nothing about whether the hook itself stays on the desk, which is what mattered here.

4. **What I couldn't do:** I didn't find a direct way to say "this hangs on the desk edge, pushed but not glued, and must not tip or slide off". I used `fixed` on most of the arm's underside, which acts like glue, and hand-written `x_bag` checks. I should have told you about that simplification. I didn't try `rests` for this, so it may do part of it.

5. **Most useful single change:** a check for hung objects, such as `check stays_on(hook, desk, load: 8 kg at hook.cup)`, using push-only contact and friction. If you want a small fix first, change the `sweep` "pass" wording.
