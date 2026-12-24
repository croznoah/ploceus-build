# p02-remote

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - There was one real failure. I wrote `fillet edges(...) 5` with no name in front, three times, and the first build stopped with E0101. The mistake was mine: the reference does say every later feature needs `add`, `cut` or `intersect`, and its example is `soft = fillet outside 1.5`.
   - The fix text misled, though: "every feature line is `fillet = <shape or operation> …`". It takes my operation word as the name. It should say: "this line has no name; write `round_1 = fillet edges(body.side(-y), body.side(-x)) 5`".
   - The quick reference contributes to this. Its comment "or fillet base.top.edges 1.5" shows a fillet without a name.

2. **Would a view have shown it?** No, nothing was built. The error pointed at the right lines, and only its fix was wrong.

3. **Confusing or missing**
   - **Water:** the part line says "keeps 187.2 ml of water standing after a rinse", but N0702 says "3.6 ml stays after draining". The first seems to ignore the floor slots.
   - **Section view:** the `z=40` section names both remotes in its title, but I couldn't see them in the pockets. The play around them was therefore not visible, and nothing said they were left out.
   - **Gap check:** my `gap(holder, remote_b) >= 0` proved nothing, because the remote rests on the floor. The result did point to `clearance(...)`, but it still counted as a pass. A warning that `>= 0` can't usefully fail would be better.
   - **Print direction:** N0604 suggests `print: -x` for strength without saying what that does to supports in the pockets.
   - **Cut-off notes:** several long notes end in "[more: --detail …]", in the middle of a sentence.

4. **What I couldn't do:** I wanted to check the tape's hold: strip size, peel and shear against the load. I used `fixed` on the whole back face, which assumes a perfect bond. The instructions list glue and tape as things no check covers. I didn't search the full docs for a workaround.

5. **Most helpful single change:** make the E0101 fix print the user's own line, corrected and with a name added. Accepting unnamed `fillet` and `chamfer` lines would work even better.
