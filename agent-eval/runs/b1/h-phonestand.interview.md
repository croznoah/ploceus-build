# h-phonestand

## Problems

A reviewer found these problems:
- judge: The front wall rises to the full 26 mm height, about 15 mm above where the phone rests, and hides roughly the bottom 11-13 mm of the screen in landscape; the design's own notes say the front lip should be low so the screen is clear

## Answer

1. **What I assumed.** I treated a low front lip as a nice-to-have. I wrote "front lip low so the screen is clear" in the design notes, then built a plain block with a slot cut into it. A block's front wall is as tall as the block, so the lip came out at the full height. I saw this in the first section render and only shortened the block from 32 to 26 mm. I did not consider the alternative: a stepped or sloped front, made by cutting the front top edge down or building the body from a polygon profile. I took the simple route because the tilted slot was the part I was unsure of. I then put a made-up figure in my reply ("hides the bottom 20 mm or so") without measuring it. The reviewer's 11–13 mm is probably closer.

2. **Did I see it?** Yes, in the first section render. The front wall was plainly as tall as the back, and I accepted it. I did not render again after shortening the block. I never worked out how much screen the lip hides: where the phone leaves the slot, versus the lip height. Nothing in the digest or renders gives that number. A check like "front wall top vs. slot opening height" would have forced me to deal with it. I also didn't check my own note against the render as a list item.

3. **Confusing or missing:**
   - The system prompt says `box` takes `w, d, h`, but I assumed `depth:` worked for a `cut box`. The error message did say what the arguments are, so that cost one rebuild, nothing more.
   - The tilt wording is hard to use. "Something standing in a tilted slot leans the opposite way to the cut's `toward`" is correct, but I still had to render to confirm the lean direction.
   - Nothing in the docs shows a stepped or sloped body. The `polygon` docs say faces are `side(i)`, but I could not tell how to build a side-profile polygon that extends along x. The "on a side face" rules leave this unclear, so I avoided it.
   - The digest reports size and volume but nothing about the geometry around a slot, such as lip heights or the slot's exit points.

4. **Single most useful change.** A documented example of a side-profile body, for example a wedge or stand extruded along x from a `polygon` with a worked "phone stand" case. It would have made the low front lip an easy choice instead of a risky one. A close second would be a digest line for tilted cuts giving where the slot meets the top face and the height of the walls either side.
