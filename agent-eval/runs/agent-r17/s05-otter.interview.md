# s05-otter

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
   - **False print warnings, the worst one.** With the feet run down to the bed, the digest said "0 mm² on the bed", "`flat.opening` a flat underside sticking out 67.4 mm over nothing" and W0754 "stands 42.6 mm tall on 0.3 mm² of bed". The base was actually flat. The part line showed `z -0.004..42.5`, so I think a few microns of cut error set the bed height, though I never confirmed the cause. The suggested fixes (chamfer, flange, brim) were wrong for this. It should ignore microns, or say "the lowest point is 0.004 mm below the flat base, at x, y". I got round it by trying five foot sizes, not by understanding it.
   - **Overhangs came late.** The first build gave them only as notes, because "nothing says how the design prints yet". I had left out `print:`, and W0750/W0751 appeared once I added it. The sculpt example does use `print: -z`, but doesn't say why it matters.

2. **Would a view or digest line have shown it?**
   - **Bed error:** only the `z -0.004` in the part line hinted at it. The bottom view I rendered after the fix looked flat, and microns wouldn't show in a render anyway.
   - **Arms and paws:** N0604 and W0750 located these well. A view with overhangs coloured in would have been quicker; I didn't check whether one exists.

3. **Other confusing or missing things**
   - `looks` asks for `seen:`, but the digest then says "observation recorded, visual match unverified". It's unclear what that achieves. I also wrote `seen:` before the last foot change and didn't rewrite it, and nothing flagged that it might be out of date.
   - The sharp-edge note N0111 gives no hint whether to act on it. The water note's "a drain hole… empties it" is irrelevant to a figurine.
   - The instructions list `ploceus inspire` without its arguments. I guessed wrong and got only a usage line, then didn't retry.

4. **What I couldn't do:** nothing I tried was refused. I would have liked a one-line soft blend of arms, paws and feet into the body. I only used fillets at the neck and rump and left the other joins sharp without trying, so that isn't a proven limit.

5. **Most useful single change:** make the bed-contact check tolerate a few microns, and name the lowest point whenever contact is nearly zero.
