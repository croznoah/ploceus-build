# x14-spice-carousel-edits

## Problems

A reviewer passed the design.

## Answer

1. Problems, in the order I hit them:
- **`weighs (6 * jar_mass) kg` (E0108).** The message was clear: "`weighs` takes a weight written out". The quick reference shows only `weighs 9 kg` and doesn't say expressions are refused, while it does show `load (mass * 9.81) N`. It should say "a plain number only".
- **`height (jar_h / 2) mm` in a load line (E0110).** "`mm` does not go in a load line" is misleading, because `height 55 mm` works. The fix line doesn't list `height` or `within`. It should say "`height` takes a plain number", if that is the rule.
- **`upper.deck.side(+x)` (E0641).** This was my mistake, and the message gave the exact fix.
- **Fillet where the scallops meet the deck rim (E0904).** The tried value of 3.75 was very useful. The text mixes "too large" with "not built yet", so the real cause is unclear.
- **M4x14 screw in a nut trap (W0685).** It said the screws "do not pass through their nuts", then "they end 1 mm past the nut's far face, and should stand 1 mm out of it". That contradicts itself, probably through rounding. N0201 said "too short to pass through" in the same build. It should print the unrounded shortfall.
- **Bearing screws drawn from the wrong side.** I had put the holes on `plate.top`, so the heads sat on top. N0201 said "bites into nothing in the design, its tip 6.8 mm out past the far …" and was cut off there. It should be a warning: "the head is on the top face; put the hole on `plate.bottom` to drive it from below".
- **A feature named `key` alongside a `let key` (E0205).** This was clear, but the quick reference doesn't mention that names are shared.
- **Load on a loose jar (W0740).** It was a fair warning, but it didn't suggest loading the deck with `height`, which is what I needed.

2. The N0201 line did show the wrong-side screws, but only as a note. A section through those screws should show it too. The other problems were all reported in the build text. No render would have explained them better.

3. Other confusing or missing things:
- `ploceus hardware lazy susan` said only "the catalogue has nothing". It could add "model it as a `reference` part and measure yours".
- N0200 said the base screws "go into nothing in the design", although `base.nuts` holds them and N0201 said so.
- `tip_angle` shows its centre of mass and total weight only when a `case:` is given. I had to work out from those totals that it uses printed weight. The docs passage I read says only that masses come from each part's material.
- The normal digest shortens long notes, so I ended up using `--detail all` with `grep`.

4. Things I wanted but couldn't write, or didn't find:
- a weight worked out from a param. Because of this, `jar_mass` and the 2.4 kg per deck have to be edited separately.
- a check for the sideways force that tips something. I worked that out by hand from the `tip_angle` output.
- a way to say that a threaded rod clamps a stack with a given tension. I used `glued: true` instead, which treats the joints as solid. I didn't search the docs thoroughly for this one.

5. Accept expressions wherever a number with a unit goes, including `weighs` and `height`. That would remove two of the errors above and keep the weights tied to the params.
