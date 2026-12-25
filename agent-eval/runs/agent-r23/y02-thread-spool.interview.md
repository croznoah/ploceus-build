# y02-thread-spool

## Problems

A reviewer passed the design.

## Answer

1. **Problems, both in my first build:**
   - **E0205:** I named a feature `bore` when a param was already called `bore`. The message was clear and its fix was right. The quick reference never says that feature names share a namespace with params and lets. One line there would have prevented it.
   - **E0532:** I wrote `edges(tube.side, tube.bottom)` for the free end of a tube grown downward with `on disc.bottom`. That free end is `tube.top`, because top follows the growth direction. The message said "the faces may not meet, may meet smoothly, or a later feature removed them", which didn't name the actual cause. It should say: "`tube` grows toward -z, so its free end is `tube.top`; `tube.bottom` is the end joined to `disc`." The quick reference warns about this for polygons laid `along -y`, but not for features grown on a downward face.
   - **W0755 (elephant foot):** this was useful, and the tested fix line worked when I pasted it in. It added "may only come from `upper.lead` failing", but the lower half's bed edge was sharp anyway. I fixed all three together, so I didn't test whether that hint was right.

2. **Would a view have shown it?** Not the naming error. For the edge error, the digest line `tube cylinder d8 h10.3 on disc.bottom` gives the z range but not which end is `.top`. Adding "grows -z, top at z 0" would have shown it. The renders didn't label faces.

3. **Confusing or missing:**
   - "keeps 0.6 ml of water standing after a rinse (10.3 mm deep)" was printed for `lower`, whose socket goes right through. It may treat the open bottom as sealed by the table. It is irrelevant to a bobbin and looks wrong.
   - N0604 suggests `print: -y` for strength, which would put a round flange on its edge. It doesn't mention the support or tiny bed contact that would bring.
   - The strength check held each half by its whole hub surface, which was my choice. It therefore says nothing about the glue joint, and the digest doesn't point that out.

4. **What I couldn't do:** I didn't find a way to state a glued joint and check it, for example `glued upper.tube.side to lower.socket`. I didn't search the topic docs for one, so it may exist. No other limit got in my way.

5. **Most helpful single change:** make E0532 say which end of the feature is which and suggest the matching edge, as W0755 does with its tested fix. A sentence in the quick reference would back it up: "`.top` is the end a feature grows toward, even when that is down."
