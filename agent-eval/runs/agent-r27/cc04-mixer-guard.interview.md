# cc04-mixer-guard

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Tipping:** the first chute was 72 mm tall and leaned out past the rim, so a knock could tip its half off the bowl. No message said so; I found it by hand calculation. My own `fixed guard_right.body.side(8)` also hid it, because it glued the ring to a rim it only rests on. The docs should say that `fixed` hides tipping, and a note could read: "guard_right only rests on bowl; X N at chute.top tips it". The final design can still be knocked off sideways, and no check covers that.
   - **Load direction:** `load 30 N on guard_right.body.side(4)` pulled the underside down in my head but pushed "toward +z" in the build. The digest did say that. The quick reference should state the default direction.
   - **Unknown check:** I wrote `check right(chute.body)`, which doesn't exist. That was my guess, not a docs error. The skip message listed the valid measures, but the build still returned exit 0. I removed the check, so nothing now guards the mouth's position against the rim.
   - **Thin lip:** 1.42 mm was my mistake, and `min_wall` caught it clearly.

2. **What would have shown them**
   - The front view showed the chute overhanging the rim, but not how little force would tip it.
   - The `loads` section showed the wrong direction.
   - The y=0 section showed the thin lip, though the check gave the number.

3. **Confusing or missing**
   - `fits_bed` passed a 244 mm part on a 220 mm bed without giving the angle. I worked out "about 45°" myself. It should say "fits turned N degrees".
   - "stands on `bowl` (z -12) on: `chute.plug`" is puzzling, since the chute sits on the ring.
   - "drops: `mixer`, let go where it is modelled" is noise for a reference part standing in for a mixer.
   - "the quick one could not answer" doesn't say why, or whether it matters.

4. **What I couldn't do, or didn't find a way to**
   - Ask for the sideways force that tips a part resting on another. I didn't search the docs for this.
   - Limit a part's position in x or y in a check.
   - Name polygon sides. I counted points to get `side(4)` and `side(8)`.

   I also never tested the halves sliding in around the hub. I could have tried `slide` lines for them, so that gap is mine.

5. **Best single change:** a tipping check for parts that only rest on others, such as `check tip_force(guard_right, at: chute.top) >= 5 N`, with an automatic note when the force is low.
