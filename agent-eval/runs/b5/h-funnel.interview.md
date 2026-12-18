# h-funnel

## Problems

A reviewer found these problems:
- judge: Spout is 28 mm across, the same as the outside of a standard 28 mm bottle neck; the opening is only about 21-22 mm, so the spout can't go in and the funnel only sits on the rim, where it can tip over and spill; Spout should be about 18-20 mm across, ideally tapered, so it fits inside the neck

## Answer

1. **Assumption.** I picked 28 mm for the spout without checking what it had to fit into. I wrote "fits a bottle neck (outer 28 mm, inner ~25 mm)" in the design comment, and that was wrong. I treated the number as if it matched a bottle mouth. The reviewer is right that 28 mm is the outside of a standard neck (PCO 1881 style), and the opening is about 21–22 mm. I did not seriously weigh the alternative of a spout that goes inside the neck. I never asked whether the funnel goes into the bottle or sits on it. I also made no tapered tip, so there was nothing to guide it into the opening.

2. **Seen in renders or digest?** No. The render showed a clean section and the digest said 0 errors, so I felt done. Nothing in either could flag the problem, because I had not modelled the bottle. The system prompt told me to model the thing a design holds or fits into as a `reference` part, and I skipped that. A bottle-neck reference with a 21.5 mm bore, and a funnel placed on it, would have shown the spout not entering. A W0520 overlap warning would have fired, and the render would have shown the funnel sitting on the rim. A probe at the neck's inner radius would have shown the same.

3. **Confusing or missing.** Nothing was misleading. The digest's note says "Not checked: fit to anything not modelled (add the phone, board or shaft as a `reference` part)", which pointed straight at my omission, but I did not act on it. The workflow's examples are boards, phones and shafts. Nothing nudges you to treat a bottle neck as something to model. I also had no source of standard sizes for bottle necks to look up. That is my own knowledge gap, not a doc fault.

4. **Single change.** Make the digest or the build ask for the mating part when a design has no `reference` part but its description mentions fitting into or onto something. For example: "design mentions a bottle; no reference part, so fit unverified". Alternatively, add a short note to the workflow listing the "inserts into / sits on" case, with a worked example of a funnel or plug on a neck reference.
