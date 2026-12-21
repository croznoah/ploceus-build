# n-fidget

## Problems

A reviewer found these problems:
- judge: Hub underside is flush with the spinner's bottom (both at z=0, only 0.6 mm apart), so a finger pinching the hub from below also touches and brakes the spinner; nothing on the bottom stands out to grip, as the head does on top

## Answer

1. **What I assumed.** I put both parts at z = 0 for one reason: so they would print on the bed with no flat gap to bridge. That was the only constraint I was working to, and the W0577 fix text pushed me toward it. It said to "stand every part on the bed (z = 0) or on another's faces sloped 45 degrees or more". I never thought about how someone holds the toy. I treated the head on top as the grip and did not ask what a hand does with the underside. I did not weigh an alternative, such as a hub base that stands proud below the spinner. I also never ran the "walk through one use" step for the bottom side.

2. **Did I see it?** No. The section view did show the flat underside with hub and spinner level. I was checking the gap and the cone fit, and I did not look at the picture from the point of view of a finger. Two things would have made it visible. One is a use-walkthrough item I had written down, for example "pinch between thumb and finger". The other is a check that compares how far the hub sticks out beyond the spinner on each face. The digest gives only each part's overall z extent, so it never showed that the hub's bottom and the spinner's bottom were the same plane.

3. **What was confusing or missing.**
   - The W0577 fix text is about printability only, and it nudged me toward putting everything flush on the bed. Nothing in it mentions handling or grip.
   - The `checked:` note says "whether it does its job (write measurable needs as `check` lines; render it and look)". That is correct, but it gives no example for hand-held toys, such as a hub protruding at least X mm on both faces.
   - The Skill tool call itself was not confusing, but I loaded `ploceus-shapes` only after the first build, and the cone arguments were hard to find without it.

4. **One change.** Make the print-in-place warning (W0577), or a short note next to it, list the hand-use questions as well. It should ask which face the hub is gripped from, whether it protrudes there, and whether the moving part can be touched while gripping. A built-in `check protrudes(hub, beyond: spinner, each side) >= 3 mm` would turn that into something I could measure.
