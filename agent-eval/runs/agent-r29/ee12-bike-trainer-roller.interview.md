# ee12-bike-trainer-roller

## Problems

A reviewer passed the design.

## Answer

1. **Problems and their messages**
- **Strength lines:** I wrote `fixed a.side within y -232..-224.5, a.side within y 224.5..232` and got "expected a value, found `.`". I blamed the negative numbers and wasted a build. It should say: "after `within …,` only another axis may follow; write a second `fixed` line".
- **Belt:** two `sweep` halves failed with E0520 and E0598 at some wheelbases. The advice "move or resize this feature a little (0.01 mm is enough)" didn't help: moving the joint and changing the bend radius both failed. For a closed ring it should suggest two half `revolve`s and two cylinders, which worked.
- **Axle screws:** "length not checked… cut it `hole(M6 clearance)`" is wrong advice for a screw into a tapped axle end that sits in a 12 mm hole. The thread there was never checked.
- **Test file:** `include` brought the parts but not the params, so I also needed `use`. The instructions could say that a fit test usually needs both.

2. **What would have shown them**
- The `variants` block showed the belt error, but the last line still said "0 errors, 0 warnings; 22 checks pass". It should count variant errors.
- Later, `single_solid(belt)` passed although half the belt had failed to build. It should be skipped.
- No render would have helped with the `within` or screw problems.

3. **Confusing or missing**
- N0311 says "`front_rail1` ranges 0° to 162.7°", while the `sequence` check passes to 180°. I never found out why.
- `revolve(…, angle:, start:)` was easy to miss: I saw it in an example in the outlines doc. I guessed where `start` counts from and confirmed it by the belt's size.
- Digests were very long with 44 parts, and part names filled the top of each render.

4. **What I could not do**
- Show the belt going slack: in the folded view it sticks out in its open shape.
- Find a round belt or quick-release pin in the catalogue. I modelled the belt, and listed the lock pin as quoted text.

5. **Most useful change:** a built-in round belt, given two pulleys and a cord size, that follows the adjustment, reports its length and stretch, and goes slack when folded. A close second is counting variant errors in the last line.
