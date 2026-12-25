# v02-chair-glide

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Stress at the drain holes:** I put three drain holes through the loaded floor. With an 8 mm floor the safety factor passed at 2.29; with 10 mm it failed at 1.46, with the peak at the same kind of hole edge. The message said "make `foot` about 1.17× deeper", but I had just made it deeper. It should say: "Peak is at the edge where `drains` meets `socket`; move or remove that hole. This value may change with the mesh."
- **Deflection fix:** it suggested "print it on its side, `part foot print: -x`". That is poor advice for a round, flared foot, which would then need supports. It should check for a flat face on that side first.
- **Press fit:** N0593 gave only "42.296 mm³ of both". I needed the squeeze per side, and ideally the push-in and pull-out force. I chose 0.35 mm by judgement.

**2. Would a view or line have shown it?**
- The section at y=0 showed a drain breaking through the socket floor, and the digest named the peak location. A stress-coloured section would have made it obvious.
- For the fit, a line such as "barb0: 0.35 mm squeeze per side" would have been enough.

**3. Confusing or missing**
- "fine FEA: the quick one could not answer" gives no reason.
- "stopped refining at 79217 tets" is in a note, while the check just says "pass". The check line should say the result may not have converged.
- My one search for press fits, across four topic files, found no guidance for TPU in a tube. I cut that output short and didn't search the rest, so it may exist.
- My `inspire` call failed because I left out the output picture. That was my mistake, as the quick reference shows it.

**4. What I couldn't do**
- **Different supports per load case:** the reference says a `loadcase` "keeps the `fixed` lines". Lawn and patio need different supports, so I used separate scratch files, and the patio and drag checks aren't in the saved design.
- **Load only where the tube touches:** I loaded the whole socket floor, about 129 mm², but the tube end covers only about 97 mm². The strength figures are therefore somewhat optimistic, and I should have told the user. I didn't try loading through the tube part, so this may be possible.

**5. Most helpful single change**
Make the strength-failure fix depend on where the peak is. At a hole edge or sharp corner, name that feature and suggest moving or rounding it, and say whether the number has settled. Suggest thickening only when bending is the cause.
