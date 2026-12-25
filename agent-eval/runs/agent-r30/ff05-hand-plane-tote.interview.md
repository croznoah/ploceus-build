# ff05-hand-plane-tote

## Problems

A reviewer passed the design.

## Answer

1. Problems, in order:
- **Fillet at the foot of the outline (E0520).** "body.bottom is only 2.18 mm wide there" was accurate, but the fix only offered a radius just under 2.18 mm. What worked was running the outline on below z=0, filleting, then cutting it flat. The fix or the edges doc should say so: "to end a round square on a flat base, extend the body past it, fillet, then cut."
- **Face names of a cut (E0641).** I guessed `seat.floor`, then `seat.bottom` and `sole.top`. The first message said `seat` "has no face `floor` left… cut away", which suggested the face had gone. The right name was `seat.opening`, described as "the cut's closed end". That reads backwards: an opening sounds like the open end. The first message did suggest `.opening`, but I didn't trust it because of the name, so one of those wasted guesses is mine. `.floor` should work on any blind cut.
- **Rounding the counterbore rim after the palm fillet (E0904).** The message was clear about the cause. Its fix meant reordering features, and I used a cone cut instead without trying that.
- **Strength check on the filleted grip (C0303).** FEA "would need about 2,169,356 tetrahedra". It suggested `ignore: [bore]`; I ignored five features and it still needed 2,261,244. The second message then said to use a plain stand-in, which worked. It should say that first when the main fillet is the cause.

2. The section view at y=0 showed the bolt path and seat well. No view labels face names, and one that did would have prevented the E0641 errors. The digest could also list each cut's face names. The fillet and FEA problems showed only in messages.

3. Other points:
- W0751's fix was to print on `-z`, "but then W0752 on tote warns". For this part that puts the layers across the grip, the weak way. The message could mention strength.
- N0111 lists "sharp outside edges running into the rounds" without saying whether they matter. I left them and did not mention them to the user.
- The check line for a skipped FEA is one very long sentence with the useful advice buried in it.
- Nothing I read gave dimensions for a hand plane. I did not run `ploceus search` or `ploceus hardware` for them, so I can't say they are missing. The sizes came from memory.

4. I wanted to run FEA on the real part with its fillets coarsened or dropped automatically. I also wanted to keep the stand-in's strength result attached to the design. I removed the load and check lines from `design.weave`, so the saved file has no strength check, only my reply does.

5. Most helpful single change: have the strength check fall back automatically to a simplified version of the part (large fillets dropped or coarsened), and report that result with a note. Curved, hand-held parts are where the check is wanted, and here it gave only an upper bound.
