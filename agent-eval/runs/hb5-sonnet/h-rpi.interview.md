# h-rpi

## Problems

A reviewer found these problems:
- judge: Ethernet and USB openings on the +x wall are mirrored (Pi 3 layout): the Pi 4 has Ethernet near the GPIO side (y≈+17.75) and USB at y≈-1 and y≈-19, so the Ethernet jack and one USB stack would hit the wall and the board would not seat

## Answer

1. **What I assumed.** I took the datasheet offsets from memory: Ethernet at 10.25 mm and USB at 29 and 47 mm, "from the bottom edge". I never decided which long edge the GPIO header is on, or which direction y points relative to it. I wrote "GPIO along +y" in a comment and then placed the right-hand ports as if the bottom edge were y = −28. On a real Pi 4 with the header on the +y side, the Ethernet jack is nearest the header, so Ethernet should be at about y = +17.75. I did not consider the mirrored layout. I also never cross-checked the port order against the USB-C, HDMI and audio side. If the board is flipped, that side's connectors are mirrored too. I did not check that either, so my −y positions may be wrong for the same reason.

2. **Did I see it?** No. The render showed notches in the wall and a plain blue board. A reference part with no connectors cannot show a collision. What would have made it visible:
   - Modelling the Ethernet and USB stacks and the other connectors as reference boxes on the board (about 21 × 16 × 13 mm for Ethernet, 14 × 17 × 16 mm for each USB stack). A wall running into a connector would then have raised W0520.
   - Labelling the ports on the render, or having the reference part mark which end is the GPIO side.

   I skipped this step. It was my miss, since the task said to model the held object's connectors from its datasheet. The tools would not have caught it for me.

3. **Confusing or missing.**
   - The workflow says "with its holes and connectors where its datasheet puts them", but there is no datasheet or library to check against. I worked from memory, and nothing warned me that I was guessing.
   - The check said `checked: … whether it does its job (render it and check your list)`. The build was clean, so it felt finished, even though a clean build only tested the geometry I had entered.
   - The `slot` and `box` side-face conventions (`slot(10, 5)` is "10 wide and 5 tall", and the 17-wide slot failed with `slot width 17 is more than its length 15`) cost me one rebuild. The error message was clear and the fix easy.
   - A slot cannot be taller than it is wide. For tall notches I had to switch to a box that "reaches past the edge" at the rim, and I only learned that from the E0519 hint.

4. **One change.** Add a built-in library of common reference boards, so that `reference pi4` gives the board with its holes, connectors and a marked GPIO side, in the correct orientation. Failing that, have the docs show an example that models connectors as reference boxes and uses them to place wall openings, for example `at board.ports`. Then port positions would come from one checked source instead of my memory.
