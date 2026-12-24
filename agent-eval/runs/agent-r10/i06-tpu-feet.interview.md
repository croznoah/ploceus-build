# i06-tpu-feet

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **`ignore:` on flex checks.** The params doc shows `check safety_factor(cage, ignore: [heads, label])`, but not which checks take it. I used it on `flex_force` and lost a build: "`flex_force` has no `ignore`; it takes `case:`, `fine:`". The message is clear; the doc should list the options for each check.
- **Flex checks ran out of time.** Six were skipped after I widened the flats, deepened the slit and added a 0.4 mm chamfer and two load cases. I suspected the chamfer, but never isolated it. The message suggests `fine: true`, which worked, but should also name the features that make the mesh heavy.
- **Push-in strain looks wrong.** It reported 15–16 N to close a leg 0.65 mm, but only 0.9% stretch, located in the window roof. My rough beam estimate is over 10% at the leg root. I noticed the odd location and didn't resolve it or tell you. The result should say whether areas near the load or support are left out, and give the strain in the pushed feature.

**2. Would a view have shown it?**
- A strain-coloured section at the leg root would probably have settled the last one. I didn't look for such a view.
- The sag was never printed directly. I interpolated about 1.4 mm from the 1 mm and 2 mm forces. A digest line "sinks 1.4 mm at 29.4 N" would help.

**3. Confusing or missing**
- "The V mouth is drawn as a straight slot at its narrowest" was useful, but I found no T-slot size in that search, so the 6.0 mm and lip allowances came from my general knowledge.
- TPU is a single entry, 0.026 GPa, with no Shore hardness. Hardness largely decides this design.
- `plug.side(4)` depends on counting polygon edges. I found no numbering rule in what I read.

**4. What I couldn't do, or didn't find**
- Find a direct way to press the foot between two rigid plates by weight. I used imposed displacements instead. `check flex` with a force exists, but I didn't try it for the weight.
- Simulate the barb going in and pulling out. I only pushed one leg sideways, so "a firm pull should take it out" was a judgement. I also didn't simulate the inner stop making contact.

**5. The single change that would help most**
A worked "soft foot" example in the sims doc: weight in, sag out, rigid plates on both sides, TPU by Shore hardness, and contact with a stop.
