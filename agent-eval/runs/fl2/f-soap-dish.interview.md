# f-soap-dish

## Problems

A reviewer found these problems:
- judge: Top outer rim is left sharp around both rounded ends (4 sharp curved edges reported), so not every outside edge is softened; The 1-4 mm tapered round covers only the ~32 mm straight middle of each long top edge and stops abruptly, leaving visible steps where it meets the sharp rim; Pocket rim edge is left sharp

## Answer

1. **Assumptions behind each problem**
   - **Sharp curved rim edges.**
     - I read "long top edges" as the two straight edges and picked them with `edges(body.top, [side(-y), side(+y)])`.
     - I had read the ploceus-edges skill, which says a partial fillet on a loft outline leaves a cap and blocks rounding the rest of that outline. I went ahead anyway to see what happened.
     - The result then conflicted with your earlier "soften every outside edge". I should have chosen between the two before building. Instead I shipped the conflicting design and asked you afterwards.
   - **Taper only on the straight middle.**
     - I assumed `1..4` would run along the whole visible long edge. It only runs over the one straight chain of about 33 mm, because the curved parts are separate faces.
     - I did not measure the straight length before choosing the selector.
   - **Pocket rim sharp.**
     - I never filleted it, and I did not consider it. When I wrote `fillet outside` in the first version I took it to cover everything. The pocket rim is an outside edge of the top face, but I never checked that it got rounded.
     - The digest listed only 24 edges rounded and no pocket rim. I did not compare that against the pocket.

2. **Did I see them?**
   - The digest told me about the four sharp curved edges. I reported them, but only after the fact.
   - The iso render clearly showed the step in the taper, and I described it as "a small step".
   - I did not look at the pocket rim in any render. A section view or a close-up of the rim would have shown it.
   - The "sharp outside edges running into the rounds" note is easy to read as informational and not as a failure.

3. **What was confusing or missing**
   - The digest line `fillet 1..4 on 2 edges` says nothing about the 33 mm length it covers. It looks like the whole side.
   - The skill's own warning ("ends in a small flat cap where the outline runs on") is accurate but sits under "Lofts and sweeps". It does not say that a tapered fillet on a loft's long edge is therefore not really possible.
   - The `fillet outside 1.5` line and its digest count (24 edges) did not mention the pocket rim, and there is no way to see which edges `outside` includes.
   - The first slot-to-rect loft failed with "34 outside edges left sharp" and no suggestion to use a matching rounded rect. I found that fix from the skill text by trial.

4. **Single most useful change**
   - Make partial or tapered fillets work on loft outlines, or make the tool refuse them with a clear message such as "taper needs the whole outline; use a uniform size".
   - A reply that says "this edge selection cannot be softened as requested" before the build would have stopped me shipping a design that breaks the earlier "soften every outside edge" requirement.
