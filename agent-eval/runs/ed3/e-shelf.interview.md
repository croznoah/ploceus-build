# e-shelf

## Problems

A reviewer found these problems:
- judge: M4 countersinks are cut into the wall-facing (+y) face of the back plate with screws pointing away from the wall; they can't be driven in when mounted. The countersinks should be on the front (-y) face with screws pointing into the wall

## Answer

1. **What I assumed.** I took "the back" to mean the face the original holes were cut in, `back.side(+y)`, and just swapped in countersinks there. I took that face as the one a screw head would sit flush with. I never asked which side the wall is on or which side a screwdriver reaches. The ledge sticks out toward -y, so the wall is at +y and the screws have to be driven in from the -y face. I did not consider that alternative. I copied the face from the existing line without checking it.

2. **Did I see it?** No. The digest said "screw heads on the +y side, screws pointing -y", and that was the problem in plain words. I read it as confirmation that the countersink was done. I rendered a section but never opened `view.png`, which broke my own rule to look after every change. Even if I had looked, a bare shelf with no wall in the picture wouldn't make the buried head obvious. A `reference` wall part against the +y face would have. So would a note like "head faces the wall side".

3. **What was confusing or missing.**
   - The note "M4 through `shelf.holes` x2 go into nothing in the design (as screws into a wall should)" treats the missing wall as fine. It never prompts you to work out which side the wall is on.
   - "Through wall" is an overloaded phrase. It means the plate's own wall, not a wall you mount on.
   - Nothing in the skill text ties "flush with the back" to a mounting direction.
   - The first-step guidance says to model the mounting object as a `reference` part. I skipped that because the request looked like a small edit.

4. **Single most helpful change.** Make the digest check screw access. When a screw hole has a head, the digest should say whether the head side is open to a screwdriver or is the mounting side. If a `reference` wall is touching that face, it should warn that the head is buried or the screw can't be driven. A one-line "head side faces the wall" warning would have caught this.
