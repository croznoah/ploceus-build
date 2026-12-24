# j03-alu-heatsink

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **The heat result looked far too good.** `temperature(led)` gave 47.2 °C with 65 mm fins and 45.3 °C with 80 mm. My fin-gap calculation gave about 75 °C for the final part, including an allowance for paste.
  - The implied cooling is about 12 W/m²K over all the fin area, which is high for bare aluminium without a fan. I infer that the solver ignores fin spacing, but I didn't confirm it.
  - The `N0700` note says only "steady conduction on 32773 cells". It should give the air cooling figure used, and whether it allows for fin gap, direction, surface finish and radiation. If it doesn't, it should say: "closely spaced fins: real temperature may be much higher".
  - A design sized to that pass alone would be much too short. My figure isn't measured either: the 65% factor for fins facing up is my assumption.
- **The joint seems to be treated as perfect.** LED and sink were 0.1 °C apart at their hottest points. The note should say "no thermal paste or contact resistance included".
- **The making note was too kind.** `N0760` said "a cutter reaches every face" for gaps 80 mm deep and 6.7 mm wide. It should flag the 12:1 depth and suggest extrusion, wire cutting, or skived or bonded fins.

**2. Would a view or digest line have shown it?**
No render would show the heat problem. A digest line with the cooling figure, cooled area and watts lost would have. The front view shows the deep gaps, but a depth-to-width figure would be clearer.

**3. Confusing or missing**
- "raise max_cells for detail" doesn't say where to set it, and I didn't see it in the parts of the docs I read.
- My search of the docs for "convect", "radiat" and "fins" found nothing on how open-air cooling is worked out. The sims page needs a short section on the method and its limits.
- The only heatsink example I found was a small one inside a fan-cooled case, not one in open air.

**4. What I couldn't do**
I found no way to state surface finish (bare or black anodised), paste resistance or fin direction for the heat check. My calculation therefore sits in a scratch script, and the design's own check still reports the optimistic number. I didn't search every doc, so some of this may exist.

**5. Most helpful single change**
Make the heat solver account for fin gap, height and direction in still air. Until then, have it warn on finned parts instead of giving a plain "pass".
