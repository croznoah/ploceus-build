# n-vibe-junk

## Problems

A reviewer found these problems:
- judge: AirPods pocket 56x48 is too small for an AirPods Pro/Pro 2 case (~60.6x45.2x21.7); the designer's stated Pro size is wrong; AirPods pocket is 32 mm deep with ~1 mm side clearance, so a flat case sits ~11 mm below the rim with no way to grip it; the claimed finger access is false; Sticky-note pocket is 64 mm deep with only 3 mm side clearance, so a pad at the bottom can't be reached or peeled; no f

## Answer

1. **Why each problem happened**
   - **AirPods pocket too small.** I used a size from memory (about 54 × 46 × 21 mm) and called it the Pro size. The Pro/Pro 2 case is about 60.6 × 45.2 × 21.7 mm, so my 56 mm length was too short. I never considered looking it up or checking a second source.
   - **AirPods pocket too deep.** I made it 32 mm deep so a finger could get in, but I didn't work out what that does. The case is about 21 mm tall, so it sits about 11 mm below the rim. The walls are tight and there is no finger notch, so there is nothing to grip. My claim of finger access was false, because I never worked through taking the case out.
   - **Sticky-note pocket too deep.** I gave it 64 mm depth and 3 mm side clearance with no scoop or cutout. A pad sitting at the bottom can't be reached or peeled. I was thinking "a pocket that holds the pad", not "a hand has to get it out". I didn't consider the alternative (a shallow pocket, a side cutout, or a lift).
   - **The cut-off "no f…" item.** I can't see the rest of that item, so I won't guess what it was.
   - **Root cause.** The system prompt told me to model held objects as `reference` parts and to walk through one use. I skipped both and wrote only a short comment list.

2. **Did I see it?** No. The renders show empty boxes from above, so they can't show a fit or a reach problem. The digest did say "untested: nothing is modelled in `org.airpods` … add it as a `reference` part", and I read it as optional and moved on. Modelling the case as a reference part would have shown the length overflow right away. A section view (`y=-32`) would have shown the case sitting 11 mm below the rim.

3. **What was confusing or missing**
   - The "untested / hollows with nothing modelled" notes sit beside "0 errors, 0 warnings", so a clean build looks like success. Nothing flags a pocket that is much deeper than anything that could go in it.
   - Nothing makes me work out the real size of common objects, and `ploceus-parts` has no AirPods case, pad or pen.
   - I loaded no skills. The pocket-by-box approach was a guess from the example. I don't know whether the docs offer a better way, such as `pocket` with finger scoops or `fit(...)`.

4. **Single most helpful change:** make the "nothing is modelled in this hollow" note a warning (or a failing check) whenever a design has a hollow cut as a holder. Have it ask for a `reference` part and a `check` such as `fits(airpods, in: org.airpods)` that also reports how far below the rim the object sits and whether a finger can reach it. That would have forced me to look up the real size and to think about how a hand gets the thing out.
