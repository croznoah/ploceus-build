# e06-hose-guide

## Problems

A reviewer passed the design.

## Answer

**1. Problems, all fixed before the final build**
- **Nut trap (my biggest detour):** I first cut a plain box, then a hex plus a box, because I had only found `hex(M3 nut)`. `nut_trap(M5, side_load:, roof:)` was in the docs, but my search was cut short and missed it. The `hex(M3 nut)` row should say "nut loaded from the side: use `nut_trap`".
    - W0685 said "have no nut trap on their axis in `stake.trap`". It should say "`stake.trap` is a box, not a nut trap; use `nut_trap(...)`".
    - W0584 then said the pocket was "open toward the ... screw's head". That looks wrong: it had about 9.5 mm of plastic above it and opened sideways. Its fix line was excellent, though.
- **`body.top.outer`:** I guessed this name. E0308 gave the right fix straight away.
- **Roller resting on its ring (W0755):** "`stake` is 0.01 mm beside it" was hard to understand, because the roller was sitting on the stake there. The suggested chamfer came with "but then W0755 on stake warns". I modelled a 0.3 mm gap instead. It should say "these faces touch; leave running clearance".
- **Rounded cap edge (W0751):** the cap prints upside down, so the fillet overhung. The message was clear. The "round last" advice should add "chamfer edges that lie on the bed".

**2. What would have shown them**
- The `x=0` section showed the nut pocket and its roof clearly. The dark stake in the back view hid the slot.
- The digest caught the other three. No extra view was needed.

**3. Other confusing points**
- N0200 says "first bite into `stake` 28 mm below the hole's face", while N0201 puts the nut's middle at 15.6 mm. The first ignores the nut.
- "stands on the table (z -150)" makes no sense for a ground stake.
- The note that the hose "does not stay" when dropped is noise here.
- The studio render left out the reference hose without saying so.

**4. What I couldn't express**
I found no way to say "in soil", so I fixed the lower 100 mm of the stake rigidly. That says nothing about it pulling loose. I also found no check for hose kinking, so that warning in my reply was judgement. I didn't search the docs for either.

**5. Most useful single change**
Put `nut_trap` with `side_load` and `roof` in the quick reference, and have W0685 name it whenever the `nut:` target isn't a nut trap.
