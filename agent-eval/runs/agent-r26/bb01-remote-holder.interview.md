# bb01-remote-holder

## Problems

A reviewer passed the design.

## Answer

1. **Problems I hit.** There were two, both on the first build.
   - **E0641, "`holder.pocket_b` has no face `bottom`":** this was my mistake. The message was clear and listed the right faces, so I fixed it in one go. The quick reference does list `.floor`, but never says that a pocket has no `.bottom`. It could add: "a pocket's bottom is `.floor`". The error could also put "did you mean `.floor`?" ahead of the list.
   - **W0641, "holds more than it names":** the back is one flat face made from three features, and I wanted all of it held. The suggested fix, "hold only its own stretch", would have been wrong here. It should add: "if the whole face is glued or taped, accept this", or offer a way to name the whole merged face. I used `accept`.

2. **Would a view have shown them?** No render would have shown either one. The digest's `loads` section did: "case main: 0 loads, 1 support" showed the missing load, and the `fixed` line said `body_b` and `web` were held too.

3. **Confusing or missing**
   - **Water:** the part line says "keeps 169.7 ml of water standing after a rinse (83 mm deep)", but N0702 says it drains through the holes and 4.31 ml stays. These seem to contradict each other. The first figure appears to ignore the floor slots.
   - **Checks on a partial build:** `safety_factor(holder)` passed while the main load had failed to build. The header does warn "partial", but the check line itself should say "main load missing".
   - **Contact and `gap`:** my `gap(holder, remote_a) >= 0` passed at 0 mm because the remote stands on the floor, so it said nothing about side play. The message did point me to `clearance`. I deleted the check and didn't replace it, so no check covers the play. The quick reference lists `gap` but not `clearance`.

   I worked from the quick reference and didn't open the topic docs, so I can't judge those.

4. **What I couldn't write.** I didn't find a way to describe the tape: its area, grip and peel. I used `fixed` on the back, which assumes a perfect bond, so the likeliest failure is unchecked. I didn't search the docs for one, so it may exist.

5. **Most useful single change.** Add a taped or glued support, such as `taped holder.back tape: VHB`, that covers the whole flat face and checks shear and peel. It would remove the W0641 confusion and test the joint this design depends on.
