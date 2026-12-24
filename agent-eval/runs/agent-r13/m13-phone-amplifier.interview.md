# m13-phone-amplifier

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**
- **Horn as one loft along a path (E0520):** "bends tighter… than the outlines reach from it (68.529 mm)" counted the width across the bend, though only the size in the bend's plane should matter. If this is a kernel limit, the message and freeform doc should say "reach is measured in every direction, so wide flat horns fail; use separate lofts".
- **Slot corner fillet:** E0520 said "the largest fillet that fits there is just under 3.19 mm". I used 3 and got E0904, "would reach outside the part". The suggested size should be tried first. Neither message suggested what worked: fillet in an oversize blank, then trim.
- **Machining note (N0760):** it said "a cutter reaches every face, no sharp inside corners" for the front half, cut from -y and +y, while the slot's floor-to-end corners were still sharp. I believe that is wrong. For the back it added a "+z" setup without naming the face that needs it. I worked out that it was the leaning slot floor.
- **Sharp corner warning (W0760):** I followed its advice to fillet, and the count went from 2 sharp corners to 4. Its `fillet(1 mm)` is also not the syntax the language uses.
- **Tilted phone:** the free-standing body sank about 0.7 mm into the slot floor. The placement doc says a tilted shape "still meets the face all round", but not that this also moves free bodies. W0520 blamed the failed horn instead.

**2. What would have shown it**
- The x=0 section, zoomed in, shows the phone's fit. The digest's z range gave away the sinking.
- The back half seen from its glue face showed the square slot corners. No view shows which faces a cutter can't reach from a given side.

**3. Other confusing points**
- Stability (N0305) judged each glued half alone: "`back` with `dowel`, `phone` on it tips over". That was irrelevant here.
- The bill of materials with weights appeared in the first, failed build but not in later output, so I worked out the final weight by hand.
- The quick reference doesn't say that a feature can't share a name with a `let` (E0205). The error itself was clear.
- "Add the strength lines to every part that carries weight" led to a check of little value on a solid block.

**4. What I couldn't write**
- One body split by a plane into two parts. I wrote the slot and pins twice.
- A design-wide "these parts are glued" line. I only found `glued: true` for the assembly checks.
- A check of horn area along its length. I estimated the sound by hand.

**5. The single most useful change**
Add a way to split one finished body into parts at a plane, treated as glued. It would remove the duplicate features, the trimmed-blank workaround and the false tipping notes.
