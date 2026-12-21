# n-desk-clamp

## Problems

A reviewer found these problems:
- judge: The M8 nut pocket opens on the underside of the lower jaw, but tightening pulls the nut down, so it slides out of the pocket and the clamp can't tighten. The pocket should open into the gap between the jaws or hold the nut captive.

## Answer

1. **What I assumed:** I used the usual nut-trap habit: put the nut pocket on the far face from where the bolt goes in. That works when a screw head pulls the nut into its pocket. Here the bolt pushes up on the pad, so the pushback drives the bolt down and pulls the nut out of the open pocket. I never thought about which way the force on the nut points. I didn't consider putting the pocket on the top face of the lower jaw (opening into the gap between the jaws), a side-slot captive nut, or a threaded insert.

2. **Did I see it?** It was visible, but I didn't recognise it. The section render clearly showed the hex pocket open at the bottom with the bolt head below it. The digest said `drops: bolt … falls clear of everything near x 30` and listed `clamp.nut` as a face the part stands on. I dismissed the bolt note as noise from a loose reference part. What would have made it visible: a note that names the load path, something like "nut in `clamp.nut` is pulled toward its open side by tightening; nothing holds it." Or a way to pose the bolt as tightened and have the nut shown with it.

3. **What was confusing or missing:**
   - The shapes doc says `hex(M3 nut)` "is a nut trap for `cut`: the nut's across-flats plus 0.3 clearance". It doesn't say which face the pocket should open on for a given load, and it has no example of a pushing screw (like a clamp screw) versus a pulling one.
   - The `hardware` checks only cover "the length … against the material" and thread engagement. They don't look at the nut at all, so `hardware M8x50 socket … "M8 nut in the trap"` passed silently.
   - The "drops: … does not stay" note doesn't tell apart a reference part I simply didn't fix in place from a real sign that nothing holds the part. So I learned to ignore it.

4. **Single most useful change:** a `hardware M8 nut at clamp.nut` line, plus a check that works out which way the screw's force acts (pulling into a head, or pushing against a face/pad) and warns when the nut pocket opens in the direction the nut gets pulled. Second choice: a worked clamp example in the docs with the nut pocket opening into the jaw gap.
