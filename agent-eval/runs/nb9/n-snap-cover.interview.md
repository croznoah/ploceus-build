# n-snap-cover

## Problems

A reviewer found these problems:
- judge: Ridge underside and groove lower face are flat and meet at 90°, with no release slope, so the cover locks on and needs prying (tools) to remove; Lead-in is a 0.2 mm chamfer on a 0.3 mm catch, nearly a square step, and the skirt edge has no chamfer either, so it is very hard to press on; Flexing member is a solid 2.6 mm skirt wall about 7 mm tall, held by the corners, with the catch about 4 mm belo

## Answer

**1. What I assumed**
- **Flat 90° ridge and groove faces.** I treated the snap as a ridge sitting in a matching groove, and that was all I designed. The skill says the holding face should be square to stay shut, or sloped 45–60° to pull open. I read that as a choice and never worked out that a square face on both sides means the cover needs prying off. I did not weigh the sloped alternative.
- **0.2 mm lead-in chamfer.** The chamfer tool rejected 0.4 mm because the ridge was only 0.5 mm thick. I shrank the chamfer until it built, instead of changing the ridge into a wedge with a polygon profile. I knew the lead-in should be 30–45° across the whole overlap, and I still shipped something close to a square step. My closing summary admitted the lead-in was weak but still called the snap workable. I also never chamfered the skirt's lower inner edge.
- **Flexing skirt.** I assumed a long wall flexes easily, so a 44 mm span with 0.5 mm of deflection would be fine. I ignored the skill's strain rule for a short thick arm: roughly 1.5·t·y/L². I made the wall 2.6 mm thick (t) and only about 7 mm tall (L). I did not consider cutting slots to free an arm.

**2. Did I see it?**
- No. The digest said the cover "comes off `case` up past a catch about 0.52 mm deep: something must bend that far", and I took that as confirmation that a snap exists. The section view was too small to show the ridge profile, and I never zoomed in on it.
- I would have noticed if the digest had reported the lead-in angle, the release angle and an estimated strain for the part that bends.

**3. Confusing or missing**
- The skill's own words: "A flat face landing on a flat face jams." It said this, but nothing flagged my design as doing exactly that.
- The chamfer error said: "use a chamfer under half that gap… or chamfer before `body` is made". This pushed me toward a smaller chamfer, not toward a better ridge shape.
- The `snaps:` note reports depth but is silent on lead-in slope, release force and strain. The same line reads as a pass.
- The skill has no worked example of a cover snapping onto a case, only hook arms. It does not say how to make a wedge-shaped ridge.

**4. One change**
- Have the `snaps:` note report the lead-in angle, the release angle and the estimated strain of the bending member. It should warn when the faces are square on both sides, or when the lead-in is under about 30° or the strain is above 2%. A cover-on-case snap example in the docs would also help.
