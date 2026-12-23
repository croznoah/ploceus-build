# d14-fold-stand

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should have said**
- **Spun cuts came out mirrored.** `cut polygon(...) along +x spin A` landed with its up axis flipped. `add` with the same outline did not, and neither did an unspun `cut`. In my small test, `spin 90` put y 10..30, z 10..20 at y 10..20, z 10..30, where a counter-clockwise turn gives y -20..-10. It looks like a bug, or else an undocumented rule. W0510 only said "the cutter misses the body: check `on`/`at` and the depth". It should give the cutter's own box and the body's box, and say if the mirrored outline would hit.
- **FEA gave inconsistent answers.** It said "fails the same way on every build", yet some of those checks passed on a later build after I changed other things. It also said "the machine was not busy" at load 7 on 8 cores. It should say that `rests` makes the run heavy and suggest a cheaper support. I switched to `fixed`, which can understate the deck's bending, and I should have told the user that.
- **An accepted warning hid a new one.** I accepted W0570 for the click bumps, and it then also covered the leg hitting the laptop. I only saw that by reading the note. `accept` should cover one named pair of features and warn again for any other.
- **`ignore:` names.** E0206 for `relief` said "define it first with `param relief`". It should say "write `deck.relief`".

**2. What would have shown them**
- **Mirrored cut:** the leg render and the `±0 mm³` line showed that the cut was missing, but not why. The digest's box appeared to be clipped to the body. A ghost of the missed cutter would have shown it at once.
- **Laptop collision:** only the N0590 text showed it. A list of colliding pairs by angle would be clearer.
- **Wobble:** nothing in the digest reports hinge play. The user raised it, and I inferred the cause from the clearances.

**3. Other confusing points**
- The W0751 fix suggested `print: body.side(2)` "(tried: it builds but does not clear this…)". That was the right side; the message didn't say that only a small bevel remained.
- Polygon sides are numbered, so I had to work out which was which. A label such as "side(2): underside" would help.
- N0102 listed `deck.feet` as standing on the table, though that face is cut 0.6 mm above it.
- `packed < 15` only checks my own sum, not the folded shape. I should have measured that.

**4. What I couldn't write, or found no way to**
- Model the deck flat and then tilt the whole part. I drew everything as spun side outlines instead.
- Measure thickness square to a tilted part in a folded pose.
- Check hinge looseness, rocking, or the push needed at the laptop's edge to tip the stand.
- Give a reference part a weight directly. I adjusted the laptop's size to reach about 2.2 kg.

I didn't search the docs fully for these, so some may exist.

**5. The one change**
Let a part be modelled flat and placed at an angle, with faces, cuts and measurements in its own axes. That would have avoided the spun cuts and allowed a true packed-thickness check. Separately, fix the mirrored cut first, because it can put a feature in the wrong place without an error.
