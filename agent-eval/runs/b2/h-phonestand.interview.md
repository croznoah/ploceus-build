# h-phonestand

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what led to them**
   - **No reference phone.** I never modelled the phone as a `reference` part, though the instructions say to do that for anything the design holds. I assumed a hand-calculated 13 mm gap and 16 mm lip were enough for a simple wedge, and I didn't weigh the alternative. So the claim that it holds a phone up to 10 mm thick is unverified, and I did no probe, section or W0520 check. I also never tested whether the lip hides the bottom of the screen. The lip is about 8 mm in front of the screen, so it might.
   - **Solid wedge.** I drew the backrest as a solid gusset because it was the quickest closed outline. I saw in the digest that it was 350,900 mm³ and still shipped it. Hollowing it or cutting a pocket was the alternative, and I chose not to spend the effort.
   - **Unsupported claims.** The "out of glare" line in my reply and the "comfortable" 70° angle came from general knowledge, not from anything I checked. I also didn't mention that a stand this deep and heavy on one side was never tested for tipping.
   - **Thin checking.** I looked at one render, the right view, and nothing else.

2. **Did I see them?** Not as problems. The right view shows the profile correctly, so it looked right. The digest only said "0 errors, 0 warnings" and a volume. A reference phone would have made the fit visible. A section render with the phone in place would have shown the lip against the screen.

3. **Confusing or missing**
   - Nothing in the tools was wrong. The reference-part advice sits in the workflow text, and the build doesn't remind you when a design that clearly holds an object has none.
   - A passing build with no warnings reads as "done". The digest doesn't say that no fit was checked.
   - The `polygon` skill says "Runs 80 along -x" and the point order isn't checked for winding. That was fine here, but I had to infer it.

4. **Single change:** have the build print a note like "no reference part: fit to held object not checked" when the design's title or comments mention a phone, board or similar. A fill ratio (volume against bounding box) would also have flagged the heavy solid wedge.
