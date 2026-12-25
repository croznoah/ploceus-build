# dd11-camera-crane-cable

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Link joint that could not be unscrewed.** I joined the link halves with an M6 set screw, though both halves are pinned at their far ends. The digest said only "30 mm long, level with the face, 25 mm of thread held". It should add: "neither `link_front` nor `link_rear` can turn about this thread, so it cannot be undone once both are pinned". I found this by reasoning, not from a tool.
- **Pan joint took over the linkage.** With `yoke` marked `continuous`, the build drove the loop from the pan. W0722 said "something in it flops" and W0720 gave false collisions. The docs do say a `continuous` line drives the loop, but not what to do when the whole loop sits on a turntable. I made the tripod turn under the jib instead. W0722 should say "`yoke` only carries this loop; its driver is `tube_rear`".
- **Level check.** `abs(height(head, pose: …) - height(head))` was skipped: "in a pose is compared with a value on its own". The params doc says measures can be subtracted and doesn't mention this exception.
- **`washer: nut` without `nut:`.** E0580 pointed at the word `nut` as if I had written `nut:`. It should say "`washer: nut` needs a `nut:`; for a knob, leave it out".
- **Bought tubes.** `made: cut` was read as a "1000 mm sheet", and `made: machined` warned about a deep bore (W0763). I had to accept that warning.
- **Catalogue collar.** The 25 mm clamp collar has exactly the bar's size, so `assembles` failed after "0.01 mm" and `assembly_order` found "no way out". It should say "zero clearance; a clamp collar opens".

**2. What would have shown them**
- No view or digest line showed the unscrewable joint. A check that takes the design apart into named pieces would have.
- The N0311 line "driven by `yoke`" showed the wrong driver straight away.
- The other problems were already visible in the messages.

**3. Other confusing points**
- W0751 suggested `print: +y`, then said "as written it does not build here, so adapt it", without saying why. `print: body.bottom` worked.
- W0751 for `hub2` was folded into `hub1`, so my `accept` for `hub2` raised W0591.
- `--detail N0311` printed the whole digest, so I had to filter it.
- The studio render left out the tripod, plates and camera without saying so.

**4. What I could not write**
- A bought tube cut to length and drilled, as its own kind of part.
- A rod end from the catalogue (it has none), or gym plates.
- A balance check about a pivot from the real part masses. I typed estimated masses into a formula, and nothing checks them against the model.
- "These pieces come apart, each under this length", which was part of the request.

**5. The one change that would help most**
A check such as `check breaks_down(at: [splice.pin, link_sleeve.pin_hole], longest: 1.1 m)`. It would undo the named fasteners, test that each can be undone and that the pieces separate, and give each piece's length and weight.
