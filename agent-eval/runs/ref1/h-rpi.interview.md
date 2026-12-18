# h-rpi

## Problems

A reviewer found these problems:
- judge: Standoffs are centred at x=±29 but Pi 4 mounting holes are asymmetric (3.5 mm from one short edge, 58 mm apart), so they belong at x=-39 and x=+19; every standoff is 10 mm off and the board cannot be screwed down; USB-C opening uses 7.7 mm from the board edge instead of 11.2 mm, so it only partly uncovers the connector

## Answer

1. **What I assumed.**
   - **Standoffs:** I knew the holes were asymmetric. My own working had x = −39 and +19. Then I wrote `corners(58, 49)`, which is always centred, and never compared it with those numbers. This was a slip, not a considered alternative.
   - **USB-C:** I used 7.7 mm as if it were measured from the board edge. I think it is measured from the first mounting hole, so I should have added 3.5 mm. The HDMI and audio offsets (26, 39.5, 53.5) came from the same memory and are probably 3.5 mm off in the same way. The Ethernet and USB-A y positions may be off too. I didn't consider the alternative, and I'm not sure of those figures.

2. **Did I see it?** No.
   - The top view showed the standoffs symmetric about the centre. The gaps note said `board touches case in 4 places` at x −32..−26 and 26..32, which is also symmetric. Both were consistent with my error, so neither raised a flag.
   - I had not given the reference board its mounting holes or connectors, even though the instructions say to. If I had, `at board.holes` would have placed the standoffs correctly. A hole sitting visibly off its standoff would also have shown in the views.

3. **Confusing or missing.**
   - `corners(w, d)` is described as "a w x d rectangle centred on the face". That's accurate, but nothing warns that datasheet hole patterns often aren't centred.
   - The build said "checked: … 1 pair of parts for overlap (0 overlap)" and gave a clean result. That reads as reassurance, even though nothing checked that the screw holes line up with the board's holes.
   - Nothing in the tools prompted me to model the board's holes or connectors. The instruction to do so is only in the prompt.

4. **Single change.** Have the build warn when a `reference` board has no hole or connector features but a part mounts or cuts openings around it. Better still, ship a library `reference` for common boards, such as a Pi 4, with the holes and ports already placed from the datasheet. Then the design would use `at board.holes` and `at board.usb` instead of numbers I typed in from memory.
