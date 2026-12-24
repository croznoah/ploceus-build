# m03-tent-peg

## Problems

A reviewer passed the design.

## Answer

**1. Problems**

- **Rounded bend on the bed.** I gave the channel's bends `r: 5`, and the build warned that 1,957 mm² needed support (W0751). The warning was right and named the faces. Its first fix was poor: "print it on its -x side … (tried: it builds but does not clear this, so adapt it)". A fix that was tried and failed shouldn't come first. It should say: "these are the stroke's bends lying on the bed; set `r: 0` there or chamfer them".
- **Notches too weak under a heel load.** The safety factor was 0.644. The message gave the peak at (13.5, 9.7, 173.9), but didn't say this was at `notch_r`. The fix, "make `peg` about 1.77× deeper", was generic. It should say: "peak is at the end of `notch_r`; make the cut shallower or thicken around it".
- **Gust result changed method.** It went from 2.13 (pass) to 1.78 (fail) after I changed only the head and the notches. The first figure came "by beam bending", the second from the FEA peak at z 110.7, right by the edge of my `fixed … within z 0..110`. That peak may be partly an effect of the fixed edge. I widened the peg without checking that. The message should say when a peak sits at the edge of a support, and when the method has changed since the last build.
- **Notch edges couldn't be rounded.** The fillet failed with E0904, and so did a chamfer on fewer edges. The first message was honest that a smaller size wouldn't help, but offered no way to do a cord notch. My other chamfer try gave E0532, "matches no sharp edges", because I had guessed the side numbers wrong. It could list which faces `notch_r` does meet.

**2. Would a view or digest line have shown it?**

- **Overhang:** yes, the digest's print note and the top view both showed it.
- **Weak notch:** only the check's coordinates. I didn't make a stress picture, and don't know if one is available.
- **Support-edge peak:** partly. The coordinates were there, but nothing linked them to the support.
- **Sharp notch edges:** the zoomed render showed them. No digest line mentioned a cord running over a sharp edge.

**3. Other confusing or missing things**

- "fine FEA: the quick one could not answer" doesn't say why, or whether to trust the result less.
- `fixed peg.body within z 0..110` was reported as "12 faces, facing -y tilted 2.8° toward -z". That average direction means little for a support that wraps round the part. The z range would help more.
- N0111, "sharp outside edges running into the rounds", didn't say whether I should act on it.
- I had to guess that `body.side(2)` was the back. The digest confirmed it only because I had put a hole there.

**4. What I couldn't write or do**

- Round the notch edges where they cross the rounded wing edge.
- Describe sand as the support. I had to use a rigid hold on the lower 110 mm, and nothing I used could estimate pull-out, which matters most for a sand peg.
- I didn't look for a way to load a cord looped through two notches. I put the force on the back face, level, so the upward part of a real guyline pull and the cord's pressure in the notches weren't checked.

**5. The one change that would help most**

Make fillets and chamfers work on the edges of a cut that crosses a rounded edge. That is the only problem left in the finished part, and the user has to fix it with sandpaper. Next would be naming the feature at the stress peak.
