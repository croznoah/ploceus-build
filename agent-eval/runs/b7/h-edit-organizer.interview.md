# h-edit-organizer

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what led to them**
   - **Fillet glitches I glossed over.** In the last iso render there is a jagged bit on the dock top near the body, and a thin vertical strip where the dock meets the body. I assumed these were harmless rendering of the join, and I didn't consider that they might be real geometry faults. The digest line `dock_vert fillet 2 on 4 edges (2 along body, 2 along dock) ±0 mm³` also looked odd. A fillet that changes no volume and touches the body should have made me stop, and I moved on. My reply said the edges looked "smoothly rounded" from a single small iso. I never zoomed in or sectioned after the fillets, which was lazy.
   - **Unrounded inner rims.** I rounded only the outline, because the full top edge set failed with E0904. I did tell you about this.
   - **Phone tilt.** I picked 15° without checking the lean-back against the pen cells. The overlap warning caught it, and I dropped the tilt to 10°.
   - **Pens never modelled.** The instructions say a fit counts only when the object is a `reference` part. I modelled the phone but not a pen, so "holds pens" was never checked.

2. **Did I see them?** Only partly. The warning for the phone overlap was clear. The fillet artifacts were visible in the render, but I wasn't looking for them. A `--section` or a close-up on the dock junction after the fillets would have shown them. A digest flag like "fillet changed 0 mm³" or "fillet touched a feature other than the one you named" would also have caught them.

3. **Confusing or missing**
   - `dock.edges(along: z)` reported "2 along `body`". I didn't expect that, and the docs don't say that edges shared with another feature are included.
   - The error "fillets that meet at a sharp corner… are not built yet" didn't say which of the edges was the problem.
   - The fix text told me to use `rounded_box`, which I already had.
   - The docs say fillet order matters, but I only learned that dock verticals must come before the top outline by trial and error.
   - The tilt direction wording ("a `cut` toward -y… phone leans back toward +y") needed a render to trust.

4. **Single most useful change:** make the fillet digest line show the exact edges it selected, with their world coordinates, and warn when one changes the volume by zero. That would have exposed the wrong selection straight away.
