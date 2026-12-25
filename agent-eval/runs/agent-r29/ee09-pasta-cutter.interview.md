# ee09-pasta-cutter

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Reserved and clashing names.** `let plate = 10` gave E0202 (`plate` is a built-in name), and `core` and `journal` gave E0205 as both a `let` and a feature. Both messages were clear. The quick reference mentions neither rule; it should say: "a feature may not share a name with a param or let", and list the built-in names.
- **`if` inside a part.** I wrote `if s < 0 { b = cut … }` and got "every feature line is `if = <shape or operation> …`". That is misleading. It should say: "there is no `if` block; write `for k in 1..1 if s < 0 { … }`".
- **`print:` with a condition.** E0101 listed what it accepts, but not how to choose per copy in a loop. It could suggest a feature face such as `side[i].body.bottom`, which worked.
- **`width(roller_a.ring) >= 149`.** This measured one 5.85 mm ring, not the row of 13. The message explained that well, but offered no way to measure the whole row. I fell back on checking my own `cut_w` number, which is weaker because it doesn't measure the model.
- **My own mistakes.** I guessed `step 1` on a param and `depth 20` outside the parentheses. The `depth` fix was good. The `step` fix, "put each feature or item on its own line", was off target.

**2. What would have shown the problems**
- **Weak hook:** the `safety_factor` failure and the 5.89 mm deflection in the `structural:` note showed it. The renders didn't, though a deformed-shape view might have.
- **Weak roller shaft:** only the `safety_factor` check showed it, and only because I wrote a load case for it.
- **Thin comb tips:** W0530 gave the place and thickness.
- **Name and syntax errors:** only the messages showed these.

**3. Other confusing or missing things**
- **Washers.** The M5 screws are drawn without their large washers. I listed those as quoted text, so no check covers them or whether they span the square bore.
- **Square bore.** "length not checked (`gear1.bore` is not a round hole…)" made me move the screws to the tapped holes.
- **Clamped machine.** The N0102 note said it "stands on the table (z -118.5)" on the clamp knobs, although it hangs on a modelled table.
- **Digest length.** It was cut to a budget, and I filtered it further myself.

**4. What I wanted but couldn't write, or didn't find**
- A plain `if` block inside a part.
- A size check across all copies of a feature.
- A washer under a screw that goes into a tapped hole. I didn't search the docs for one.
- A check that dough feeds, cuts and releases. Nothing I saw covers that.

**5. The single most helpful change**

Add `if condition { … }` inside parts. Left and right parts that differ slightly are common, and the `for k in 1..2 if s < 0` workaround is hard to guess. Until then, the E0101 message should show that workaround.
