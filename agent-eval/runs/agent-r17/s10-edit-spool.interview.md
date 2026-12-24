# s10-edit-spool

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what the messages should say**
   - **Face name (E0641):** I wrote `axle.rod.side` on a `tube`. The quick reference only says "a cylinder's `.side`"; it should add "a tube's are `.outside` and `.bore`". The error itself listed the right names, so the fix was quick.
   - **Axle overlapping its seat (W0520, W0570):** this was my mistake, from imitating a round seat with a `spline`. Both messages were right. A hint such as "for a round seat, cut a cylinder" would help.
   - **Window roof (W0752):** the fix said "`windows` is the slot `spool` runs along as `axle` slides". That is wrong, because it is only a lightening window. The "45 degree point" advice further on was what I needed, and it should come first.
   - **`assembly_safety` pass:** it passed at 11.3 while saying the axle was "pressed with 0.0149 N", under a 40 N load. W0740 separately said loads aren't carried across joints. The check should say "not answered: the load did not reach the stand".
   - **Rod chamfer (W0644):** it called a chamfer on the rod's end an "inside corner left sharp". It is an outside edge, and the stress came from my clamping the end face. I removed the chamfer, so the user now has to deburr the rod by hand. It should ignore outside edges at a `fixed` face.

2. **Would a view or line have shown them?**
   - The overlap was in the digest, and an end-on section at the seat would show it.
   - The "0.0149 N" was in the check line, but easy to miss beside "pass".
   - The false W0644 and the wrong W0752 reason would only show by comparing the text with the model.

3. **Other confusing or missing things**
   - The digest hit its 8000-character limit, while `--detail all` was very long. Something in between would help.
   - The bill of materials lists "608 ball bearing" four times instead of "x4".
   - I saw no line confirming the bearing's bore fits the rod, or giving the play along the stack. I worked out the play myself and looked at a section.

4. **What I couldn't do**
   - `ploceus hardware 8 mm rod` found nothing, so I modelled the rod as a machined part.
   - I wanted a load to pass from spool to plug, bearing, rod and stand. I used separate load cases with assumed supports instead.
   - I estimated the tipping pull by hand. The docs mention `tip_angle(…, case: …)`, but I didn't try it, so that may not be a gap.

5. **Best single change:** carry loads through joints and bearings to whatever holds them. Until then, never show "pass" when the load didn't arrive.
