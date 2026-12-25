# dd01-sd-card-key

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
   - **Root fillet on the wrong edges.** `fillet edges(web, [core, arm_l, arm_r]) 1` was meant for the inside corners of the flex slots. It also rounded the long outer edges, where the arms lay flush with the web. No message named this. I'd want: "`roots` also rounded 2 outside edges where `arm_l` is flush with `web`".
   - **Foot chamfer.** This then failed with E0904: "the chamfer would leave a step where a round's edge stops short". It gave a coordinate but not the cause, the `roots` fillet. It should name the feature that made that round.
   - **First pull test.** It gave 25.1 mm deflection and a 0.793 safety factor, partly because the model left out the sleeve wall behind the arm. The fix offered was only a thicker part, a shorter span or a rib. It could add: "`sleeve` is 0.2 mm away on this side; if it backs the arm, add `rests`".
   - **W0751.** It suggested printing on `-x`, while admitting that this triggers W0755. Its other suggestion, a 45° chamfer, was the useful one and should come first.
   - **My own mistakes.** One failed edit was a bug in my Python script. The thin wall and the overhanging rounds were my design choices, and the checks caught them properly.

2. **What would have shown them**
   - The z=3.3 section and the open-pose render both showed the bad fillet. The failed check also pointed to "where `roots.face` meets `web.side(5)`".
   - Nothing showed whether a squeezed arm clears its window without hitting the card bed. N0300 says only "something must bend that far". I worked out the 2.5 mm squeeze by hand, so that clearance is not confirmed by a check.

3. **Confusing or missing**
   - "fine FEA: the quick one could not answer" and "stopped refining at 27372 tets" sit beside a plain pass. I can't tell how far to trust the 2.26 result.
   - Neither the example search nor the hardware catalogue had anything for microSD, so the card size came from my own knowledge.
   - Polygon sides are known only by number. I counted points to find `side(14)` and `side(17)`, and adding a point would shift them.

4. **What I couldn't write**
   - Names for polygon sides, such as "tooth" or "pad".
   - A mirrored half outline. I didn't look for one in the docs, so it may exist.
   - A single check that squeezing the pads releases the catch, with room to spare. I didn't find one, though I read only part of the docs.

5. **The change that would help most**
   - A snap-release check: push the pads a stated distance, then report whether each tooth clears its window, what the arm touches, and the force and strain.
