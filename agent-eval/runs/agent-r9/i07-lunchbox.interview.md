# i07-lunchbox

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the message or doc should say**

- **Lid hard to line up.** This was mostly my design error: long latches entered tight recesses (0.8 mm per side) before a 3 mm lip. No tool mentioned it. The snap-fit doc covers arms, catches and strain, but the parts I read don't say "something must guide the lid before the hooks meet their catch". Its box-and-lid example has no guide lip either. The motion note could add: "first to enter: `lid.hooks`, 0.8 mm side play, at 23 mm; `lid.lip` enters at 3 mm, after the catch."
- **Sharp inside corners.** The 2.5 mm floor round was my choice, and I left the rib corners sharp. Nothing flagged those as hard to clean.
- **Rounding where the lip meets the lid.** `hollow.floor.edges` failed with "matches no sharp edges of the part". For a cut placed with `at {…}` going up, `floor` is the open end and `opening` is the closed end. The fix should have said "did you mean `hollow.opening.edges`?". Instead, one fix suggested `hollow.floor` and admitted that would fail next. I tried about eight selectors.
- **Rib fillet (E0520).** It blamed `cove`, but I think the real limit was the nearby wall bend, 1 mm from the rib. Moving the slots 2 mm inward fixed it. It should name the face at the other end of the narrow strip.
- **Lid strength.** `assembly_safety`, `safety_factor` and `deflection` never gave a result. `fine: true` was suggested, then stopped with "too many" elements. I removed the load lines and used a hand calculation, so no check in the file covers lid strength.

**2. Would a view have shown it?**

- **Alignment:** yes. A section at x=50 with the lid raised 3, 7 and 23 mm shows what enters first. I only rendered that way after your complaint. No digest line gave the order.
- **Corners:** the open-box view showed the sharp ribs. N0111 is about outside edges, not inside ones.
- **`floor`/`opening` mix-up:** no view I used labels face names.

**3. Other confusing points**

- W0570 said "contact extends past the 15 mm snap window". That was useful, but its fix never suggested a short ridge with relief above it, which was the answer.
- N0301 called `box` "the likelier part to give", though the lid's arms are what bend.
- `snap_strain` uses the full 1.2 mm overlap, while the motion note says 0.9 mm. The difference isn't explained there.
- `tub` "cannot grow by -2.1 mm" didn't say which corner or what radius was needed.

**4. What I couldn't write**

- A check such as "the lip engages before the hooks".
- A simple plate-strength check for a lid resting on a rim.
- One selector for "all inside edges of this cavity, ribs included".

**5. The one change that would help most**

Add an engagement-order line to the motion digest for every sliding lid: what enters first, at what height, with how much side play, and whether anything guides it before the snap. Add a guide lip to the snap-fit example to match.
