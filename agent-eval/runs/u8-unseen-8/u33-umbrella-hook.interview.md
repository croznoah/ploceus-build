# u33-umbrella-hook

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the message or doc should have said**
   - **Missing countersinks (the serious one).** I wrote `hole(d: 4.6, csk: 9.6) at {…} along +y through`. No countersink was cut, and there was no error or warning. The digest even said "hole d4.6 csk d9.6 … screw heads on the -y side". I don't know the cause; my guess is that `through` cutting both ways moves the head off the start point. It should cut the head there, or say "countersink removed no material".
   - **`recess.floor` (E0515).** The message said "a later feature covered or cut it away", but no later feature had. I had started the cut at its bottom and run it outward, so its "floor" was in the open air. The suggested fix, `body.bottom`, was the wall side, so the heads would have faced the wall. Better: "this cut runs out of the part, so its floor is in air; start it on the front face".
   - **Snap warning (W0570).** It said "too big to be a snap: 10 mm the way it moves". When I narrowed the arm from 10 to 8 mm, it said 8 mm, so it seems to report arm width as travel. N0301 correctly gave a 0.35 mm catch in the same build. I had to accept a warning I believe is false.
   - **Mirrored copies (W0515).** It said copies "sit exactly on earlier copies: 1 of the x2 are real", but the digest showed cuts on both sides. It seems to compare placement points, not shapes. Moving the anchor point cleared it.
   - **Hooks pointing up.** I used `wells.floor` on a freely placed box, and the hooks grew along +z. That was partly my mistake, but the hook line could warn "arm runs along the cover, not out of it".

2. **What would have shown them**
   - **Countersinks:** the section at x=48 showed plain holes. The digest did too: −319.1 mm³ is exactly two plain 4.6 mm holes through 9.6 mm. I missed that on the build where it first appeared and only caught it from a section one build later.
   - **Hooks:** the zoomed z=93 section, the failed `latched` check and the overlap warning all showed it.
   - **False warnings:** the z=93 section showed a normal catch, and the feature table showed both mirrored cuts.

3. **Other confusing points**
   - `snap_strain` passed my 0.02 limit while W0586 said the hook "cracks the first time it snaps in". My limit was too loose, but the pass line could say it exceeds the one-time limit.
   - The passing strain line still advises "lay it flat so it runs along the layers", even when the strain is within the repeated-use limit.
   - The digest is long. In my first two builds the start of the output was cut off, and problems are printed more than once.

4. **What I wanted but couldn't do directly**
   - Place a countersunk hole on the bottom of a recess in an upright plate and trust it. I used a separate cone instead.
   - Get a matching catch and slot from `snap_hook`. I worked out the ledge, slope and clearances by hand, which took several cuts.

5. **Single most helpful change**
   Check that every requested sub-feature (countersink, counterbore, hook catch) actually changed the solid, and raise an error if it didn't. The digest should report what was cut, not repeat what was asked for.
