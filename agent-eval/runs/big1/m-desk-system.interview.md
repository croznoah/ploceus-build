# m-desk-system

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what led to them**
   - **Pen cup overhang.** I first made the cup Ø56 and centred it on a socket. I assumed a 60 mm module limit from the 64 mm pitch applied to the cup too, and I forgot the socket sits only 25 mm from the tray edge. The cup overhung the tray by 3 mm. I found this only after the first build, from y = −53 in the digest, and cut it to Ø48. I hadn't weighed the edge distance against the footprint beforehand.
   - **No reference parts.** My own workflow says to model the phone, a card and a pen as `reference` parts. I skipped that because the sizes seemed obvious, so none of those fits is actually verified. The card slot is 56 mm for a 55 mm card, which leaves only 0.5 mm per side. The phone stand is 60 mm wide for a phone about 75 mm wide. I said both in my reply, but I should have modelled them and sized the stand properly.
   - **Loose, tippy modules.** I gave the plug a plain 0.3 mm clearance on every side, with no friction rib or detent. A Ø48 × 90 mm cup full of pens on a Ø14 plug will wobble. It could tip or lift out when someone pulls a pen. I considered the clearance only as a print fit and never as a retention or stability question.
   - **Phone lean not checked.** I relied on the sign convention in the placement doc (cut `tilt toward -y` makes the phone lean toward +y). I never viewed the tilted slot from the side to confirm it.

2. **Did I see them?** The overhang showed up in the digest numbers and not in the renders. The 3 mm overhang was hard to see in the pictures. The other problems were not visible in the renders or the digest. A reference phone, card and pen would have shown the fit problems as W0520 overlap warnings or a gap number. A side view of the phone stand with a reference phone would have shown the lean.

3. **Confusing or missing**
   - The digest said "Not checked: … whether it does its job". That is honest, but nothing prompts a stability or tip-over check.
   - I saw no warning when a part's footprint runs past the edge of the part it sits on. The digest reports "touches … y −49.2..3", which gave no hint of an overhang.
   - There is no guidance on plug retention, such as a snap fit or an interference rib.

4. **Single change.** Have the build warn when a part sits on another part but its footprint, or its overall extent, runs past the supporting face. A tip-over check would help as well: warn when the centre of mass lies outside the plug or contact footprint, or when height is large relative to it. The overhang would then have been flagged on the first build, and the tall-cup-on-a-small-plug weakness would have been exposed too.
