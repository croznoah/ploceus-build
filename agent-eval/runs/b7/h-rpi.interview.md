# h-rpi

## Problems

A reviewer found these problems:
- judge: +x end port openings are mirrored (Pi 3 layout): the Pi 4's Ethernet is at y≈+17.75 next to the GPIO header and its USB stacks are at y≈-19 and -1, but the design has Ethernet at -17.75 and USB at +1/+19; the Ethernet jack (y 9.75-25.75) lands on the wall left between the USB openings (y 8.25-11.75), so the board cannot sit down on its standoffs

## Answer

1. **What I assumed.** I remembered the Pi 4's port positions from memory and did not check them against a datasheet. I took the datasheet's y measurement (Ethernet at 10.25, USB at 29 and 47) as running from the board's −y edge and added −28 to each. I never asked whether the datasheet's origin or its y direction matched my coordinate frame. I also never considered the mirrored layout, in which Ethernet sits next to the GPIO header at +y. The y values I wrote down are the ones from the Pi 3 layout.

   My own numbers showed the error, and I missed it. The Ethernet opening ran y −26..−9.5 and the USB openings ran −6.25..26.25. The two USB openings are 18 mm apart, and I never checked that against the Ethernet jack's real width of about 16 mm. I also didn't think about the board's orientation: GPIO on one long edge, USB-C and HDMI on the other.

2. **Did I see it?** No. The renders only showed notches in the walls, and the board was drawn as a plain slab with no connectors. The build gave no sign of a problem, because the reference part was a bare 85 × 56 × 1.6 box. The digest's "touches case in 4 places" note looked right, since the standoffs were fine.
   - **What would have made it visible:** a board reference with its real connector bodies (Ethernet, USB stacks, USB-C, HDMI, audio) and the GPIO header. Then the overlap check, W0520, would have flagged the jack landing on a wall. A labelled GPIO header in the render would have shown the orientation at once.

3. **What was confusing or missing.**
   - **Port data:** nothing in the docs gives a Pi 4 layout or any standard board template. The prompt says to place features from the reference part's datasheet positions, but I had no datasheet. I wrote the coordinates from memory and nothing flagged the gap. The only reference part available is a bare `box`, with no way to attach connectors or labelled features to it.
   - **Edge placement:** I had to do the offset arithmetic myself (`-28 + 10.25`). The tools offered nothing like "from the board's own corner", and that is where the sign error came in.
   - **Side-face coordinates:** `on body.side(+x)` takes `at {y, z}` in part coordinates. I could not tell from the docs whether y runs the way the datasheet's y runs.
   - **Digest wording:** the checked note said "whether it does its job (render it and check your list)". That put the whole burden on my eyes, with the board drawn without any ports.
   - **E0519 message:** I hit "no wall behind this point… the point is off the face". That was a legitimate error, but it was not part of the real problem.

4. **Single most useful change.** Let a `reference` part carry its real features: connector bodies, header and hole positions, each with a name. Then `at board.usb_a` could place the openings, the overlap check would catch a mismatched wall, and the render would show the orientation. A library of common boards, the Pi 4 included, would be the practical form of this.
