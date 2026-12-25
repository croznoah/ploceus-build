# ff04-wine-crate-shelf

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **The joined strength check gave no answer.** `assembly_safety(top) >= 3` was skipped: "did not finish within its budget (7.4 s…)". The advice was `fine: true` or "a slice of the part". I tried neither. I fixed the rails at their tabs and the top at its slots instead, and tested a simplified one-piece copy in `scratch/`. So the sideways push isn't checked in the saved file. The message should say what to do for a glued assembly, with an example.
- **I found no way to say "glued".** The sheet topic's plywood example uses tabs and `assembly_safety`, but never says whether the joints count as glued or loose. It should.
- **Tab shoulders.** The sheet topic covers round corners in slots, but not the inside corners beside a tab, where the bit also leaves a radius. Its example has plain tabs. I added reliefs by hand. I didn't test whether `makeable` catches their absence.
- **Fitting on one sheet.** My search of the docs found no layout tool or check, so I did the sums by hand.

**2. What would have shown it**
- **Shoulders:** `render --part rail1` shows the corners, but only if you know to look. A digest line such as "inside corner sharper than the 6 mm bit" would be better.
- **Sheet fit:** no view I used shows it. The digest gives flat sizes per part, but no total or layout.
- **Skipped check:** the digest showed this clearly.

**3. Confusing or missing**
- "3 checks pass, 1 not run" sits beside "0 errors, 0 warnings", so an unanswered strength check is easy to miss.
- "let go: only the first 4 parts held up by others are let go each build; not checked whether `top` stay on" is hard to understand.
- The one-piece copy got a note about a "250 mm sheet", though I hadn't marked it `made: cut`. That was noise.

**4. What I wanted to write**
- `glued rail[1].tabs to side[1].slots`, with a glue strength.
- `check fits_sheet(all parts, 600 x 1200, gap: 12)`, plus one DXF of the whole layout.
- A tab feature that adds its own shoulder reliefs and cuts the matching slot.

**5. The single most useful change**
Add a sheet layout check with a combined DXF. "From one sheet" was an explicit requirement, and it's the one the tools couldn't confirm. A glued joint would come second.
