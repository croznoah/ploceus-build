# e11-iris

## Problems

A reviewer passed the design.

## Answer

**1. Problems I hit**
- **Set screws as stops:** the ring's stops and retention rest on three M3x6 screws in arcs. The digest only said "1x M3x6 set screw at `ring.lock0`". It gave no tip position, thread engagement or fit in the groove. It should say something like "tip at r 60.1, 0.5 mm from the arc floor; stops the ring at -0.3° and 52.8°", or "not checked as a stop".
- **Motion result:** the assembly doc promises "`motion: … moves freely, hits nothing`". I searched the digest and never found that line. I based "hits nothing" on N0100's "19 joints through their range of motion", the absence of W0570, and a few gap checks. N0100 should state the result.
- **First-build warnings:** these were my mistakes: a flat groove roof (W0751), short screw thread (W0582) and sharp slot edges (W0755). The messages were clear and the fixes worked.
- **Dowels:** the catalogue says "l min 10" and I needed 6 mm, so I wrote the name in quotes. I also left out `at ring.pins`, so their fit was never checked. The note told me so, and I should have acted on it.

**2. What would have shown it**
A section through a set screw (`z=40`) would show the arc, but I didn't render one. I don't know if it would draw the screw: the studio views showed only an empty hole. W0751 and W0582 were already in the digest.

**3. Confusing or missing**
- "A pin in a slot … is a small part of its own" doesn't say what to do when the pin is moulded into the ring.
- N0311 repeats the same facts for all six blades and calls harmless reversals "dead points".
- I found no iris example in the docs, and `inspire iris box` returned a phone stand and a ribbon.
- I guessed that `hardware` works inside a `for`. It did, but I hadn't seen that documented.

**4. What I couldn't write**
- I found no way to drive a blade from a pin that is part of the ring. I used separate steel pins mainly so the linkage would solve, which adds six bought parts.
- I saw only a constant ratio for `follows`; a formula such as `40*sin(ring - 20.5)` would have helped.
- I found no way to declare a screw tip in a slot as a joint's stop.

**5. Most useful single change**
Let a joint use a feature as its pin, for example `blade[i] pin ring.pins[i] in blade[i].drive`. If hardware counted too, the same line could check the set screws as stops.
