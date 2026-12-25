# x13-aquarium-lid-edits

## Problems

A reviewer passed the design.

## Answer

You didn't list the reviewer's findings, so these are the problems I hit myself.

**1. Problems and messages**
- **Sag:** nothing in the digest warned that a lid bolted from six pieces might sag. My `deflection(back_mid)` check passed at 0.369 mm because I had written its side bolts as `fixed`, although they join panels that can sag too. That was my modelling choice, and I did tell the user the whole lid was unproven. A useful warning: "`fixed` bolts lead to parts that also move; this is not the sag of the assembly."
- **False pass:** I first started the bolt holes 2 mm clear of the ribs. Notes said "bites into nothing in the design", or put the nut on the wrong rib, but there was no warning. `assembly_safety` still passed at 22.8, while its detail said parts were "apart", pins came "loose" and one joint was "pressed with 8032 N". It should fail or skip, and say "this bolt does not clamp both parts".
- **Hinge knuckle (W0516):** the warning stayed after I added a block that joined the knuckle properly. It cleared once I put the block before the knuckle. It should say that it judges the feature at its own step.

**2. What would have shown them**
- **Sag:** a deflected-shape view of the bolted assembly under its own weight. I know of no such view.
- **Bolts:** the N0201 lines and a zoomed bottom view did show this one.

**3. Confusing or missing**
- The hardware doc says the head goes at "the face it is `on`, or its `at` point". It should add: "start the hole exactly on the rib face, not in the air."
- The FEA refusal suggested "a larger radius there (wider facets)", but that test model had no curved faces.
- "stands on `tank` (z -16)" gives the rib bottoms, but the lid rests at z 0.
- The "comes apart" note sends `pin1` "toward +x", which is into the hatch. I worked out the room to insert the pins by hand.
- Variants said "3 not run" without a reason in the output I read.
- Two neighbouring panels were drawn in nearly the same blue.

**4. What I couldn't do**
- I couldn't get a sag figure for the whole bolted lid. `assembly_safety` ran out of time once the bolts were right, even with two panels. My one-piece stand-in needed about 369,000 tetrahedra or more, so I compared a 100 mm strip instead. I didn't try the suggested `fine: true`.

**5. Most useful single change**
- Add a fast plate-and-beam solver for bolted, ribbed panels, with `check assembly_deflection(...)` covering self-weight and creep.
