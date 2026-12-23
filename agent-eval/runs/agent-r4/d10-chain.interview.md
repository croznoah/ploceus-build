# d10-chain

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message or doc should say**
   - **`part seg[1] {` outside a loop:** I got "expected `{` to start the part's features, found `[`". It should say "`name[i]` can only be declared inside `for`; write `seg1`".
   - **`let` inside looped parts:** "`fx` is defined twice" doesn't say why. It should add "a `let` in a part is shared by the whole design; write `fx[i]`". I didn't see that rule in the sections I read.
   - **Mixing `part seg1` with looped `seg[i]`:** checks said "unknown name `seg`… did you mean `seg5` (tried: it builds)?", which would check the wrong part. It should say that `seg1` and `seg6` were declared outside the loop.
   - **Looped joint line:** "unexpected `[` after this assembly line" gave no cause. I guessed `on seg[i - 1]` and wrote the lines out. It may have been the same mixing problem; I didn't test which.
   - **E0341, "the outline crosses itself":** this was a knock-on from the duplicate `fx`, yet it said "fixing this line is the whole fix". It should point to the earlier error.
   - **W0577 on the retaining ridge:** it said "14 mm² of `seg2`'s underside lies flat", but the only likely face was my 45° ridge. Making it steeper cleared the warning. The docs recommend "45-degree faces", so either 45° should pass or the docs should say steeper. The message should name the face and its angle.
   - **Sliver on the tip:** this was my geometry mistake, and the message was clear.

2. **What would have shown them**
   - The top view and `min_wall(seg6)` both showed the sliver.
   - For W0577, a render highlighting the fused area would have helped. The y=0 section I viewed didn't make it obvious.
   - The rest were naming errors, so no view would help.

3. **Other confusing points**
   - "moves freely, hits nothing; stopped at -25° (`seg2` meets `seg1`)" doesn't say whether contact is at the limit or just past it.
   - Only the first two joints got a "print in place" line. The other three were listed as "snaps", so the digest never confirmed that they print free. I should have told you that.
   - `seen:` clears the look warning without proof of looking. I wrote mine before viewing the final render, partly from earlier pictures.

4. **What I couldn't write**
   - Local `let`s in a looped part.
   - One loop for the whole chain, joints included, with different first and last segments.

5. **Most useful single change:** add a tested print-in-place chain example to the docs, with looped segments, different ends, nested joints and a captive ridge that passes W0577.
