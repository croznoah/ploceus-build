# aa07-tube-notch-jig

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **`flat: true` on the bushing seats (E0323).** This was my guess. The syntax summary shows only `hole(M3 clearance|tap|d:,flat:)`, and I didn't look further. It should say "`flat:` = across-flat length of a D-shaped hole; blind floors are already flat". The error itself was clear and gave the right fix.
   - **Thumb screw drawn from the wrong side.** I cut its hole with `cut cylinder … along +x`, starting inside the channel, and the head landed on the opposite wall. No message said so. Instead I got W0584 ("tightening pulls it out"), W0685 ("use M5x40 … tried: it builds") and W0581 ("use a 6 mm screw"). The last two contradict each other, and none names the cause. A better message: "head placed at the -x end of `body.screw`; to put it at +x, cut the hole on that face".
   - **Wrong hint on those warnings.** Each said it "may only come from `body.seat_t` failing". The seat had nothing to do with the screw.

2. **Would a view have shown it?** Yes, for the screw: the front view and the `z=0` section showed it at once. In the digest, "the screw ends 15.3 mm before it reaches the nut" hinted at it, but a head position and direction would have been plainer. The `flat` mistake needed only its error.

3. **Other confusing points**
   - `gap(body, bushing1)` passed at 0 mm because the bushing rests on its shoulder. That says nothing about the 0.1 mm bore fit, so my check was weak. The message did point to `clearance`.
   - N0604 suggested printing on `-x` for strength without mentioning what that does to supports or the bushing seats.
   - The water note (N0702) was noise for a drill jig.

4. **What I couldn't write**
   - I found no way to describe a thumb screw that runs through a captive nut and presses on a part with its tip, with the head standing off. The assembly doc lines I saw cover this only for set screws in tapped holes. I didn't try cutting the hole on the outer face or search further.
   - I drew the screw as a `reference` part instead. That lost the `hardware` line, so the screw and nut are no longer listed as hardware to buy, the nut isn't drawn, and its fit wasn't checked.
   - The catalogue had nothing for `drill bushing`, so I modelled it as a tube.

5. **Most useful single change:** support clamp screws in `hardware`, for example `hardware M5x16 thumb screw … nut: body.trap presses tube.bar`. It should state which side the head is on, and check nut engagement, travel and tip contact.
