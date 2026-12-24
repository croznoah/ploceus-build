# l10-snake-puzzle

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **`^` for powers (E0003):** the message was clear and gave the fix (`pow(x, 3)`). The quick reference never says how to write a power, though. It should list `pow`, `sqrt`, and that `sin`/`cos` take degrees.
- **Rounded corner beside a spline (E0341):** this was my mistake, since the instructions say those corners "take no radius". The message was good.
- **Snap warning (W0585):** "`link3` snaps onto `link2`… too stiff to bend that far" was misleading for links that are printed together. It was gone after I added `print: -z` and fixed the tail, but I changed several things at once, so I can't say which did it. If the print side matters, it should say: "If these print together, add `print:` to both parts."
- **No print-in-place confirmation:** the docs promise a line starting "print in place: … print together, already assembled". My search of the final digest and notes didn't find it. I relied on the gap checks and the lack of W0577, and should have told you that.
- **Full curl:** each joint reported "moves freely, hits nothing", but with all joints bent the tail runs into the head. The digest should say: "each joint was tested alone; at all limits together, `tail` meets `head`".

**2. What would have shown them**
- The posed top view showed the curl collision, but the pose render printed no collision warning.
- The z=5.5 section showed the knobs held in their sockets.
- No picture would settle the snap or print-in-place questions; those need a digest line.

**3. Other confusing points**
- "moves freely, hits nothing; stopped at -25° (`link2` meets `head`)" seems to contradict itself.
- The digest repeats nearly the same notes for all 13 links, which buried the useful lines. Identical links should be grouped.
- `inspire "articulated snake print in place"` returned a phone stand and a ribbon. It should say it has no close match.
- My tug check gave a safety factor of 40.8, but it loads one link and doesn't test the knob pulling out of its socket. Nothing in the digest pointed that out.
- I also misdescribed the length: 208 mm overall is right, but tail to snout is about 202 mm, not 200 mm to the tongue fork.

**4. What I wanted but didn't have**
- A simple way to check that a printed-together joint holds under a pull. I didn't look into whether `assembly_safety` can do it.
- A single way to pose every joint; I scripted the list of 14 angles.
- I skipped separately coloured pupils without trying, because I wasn't sure how touching parts of different colours would be treated.

**5. Most helpful change**
Always print one print-in-place verdict for the whole chain: whether it prints free, the smallest gap, whether the links stay captive, and what collides when all joints are at their limits.
