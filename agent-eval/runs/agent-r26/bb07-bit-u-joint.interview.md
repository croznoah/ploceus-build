# bb07-bit-u-joint

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **False W0577 on the 6 mm pin.** It said the pin and fork "cannot be put together as modelled", but it is a plain pin in a through hole. With 0.02 mm clearance it warned; with 0.05 or 0.1 mm it didn't. `assembles` passed at 0.1 mm but couldn't decide at 0.05 mm. The same fit gave no warning in an earlier build. It should say "clearance is below what this test resolves" and recognise a round pin on the hole's axis.
- **Fork root fillet and edge chamfer.** This took several tries. E0532 said `edges(hub.top, ears)` "matches no sharp edges" but didn't name the pairs that do meet there (`gap`, `round`). E0520 suggested one fillet for both sets of edges, but I needed a fillet and a chamfer. Chamfering last gave E0904, "not built yet". Only a 0.4 mm fillet after the chamfer worked, and E0520 could have offered that size.
- **Socket fork strength run.** Fine FEA "gave no result" after a small fillet change. It should name the feature that broke the mesh. I got an answer by ignoring `rim`, `mouth` and `step`, and should have told the user.
- **Hex socket.** W0760 suggests rounding the corners or drilling reliefs, but never mentions broaching.

**2. Would a view have shown it?**
- The forks first collided only when bent both ways at once. The N0300 line said "moves freely, hits nothing" because it turns one joint at a time. My posed `gap` checks found it.
- `makeable` found the 0.42 mm wall beside the cross hole. A section at y=0 would have shown it too.
- No view would have settled W0577.

**3. Confusing or missing**
- "It drags on it and does not push into it" appeared for loads across a bore, which do push on its wall.
- A hex's sides are named `side(1)`, `side(-y)`, `side(3)` and so on, so `side(2)` failed. The end of a hex placed on a bottom face is `top`.
- W0599 called a machined joint "a figure" and asked for a `looks` check.
- I found no universal joint example in the docs.

**4. What I couldn't write**
- One joint bent at a fixed angle and spun through a full turn. I generated 24 poses with Python.
- Contact between pin, block and forks in one torque run. I fixed each pin's middle instead, so the 6 mm pin's 9.1 doesn't test its cross hole. I only estimated that by hand, and should have said so.
- "This hex is broached" as a making step.

**5. Most useful single change**
Add a universal joint to `assembly`, with a bend angle, that checks collisions through the full turn and works out the pin loads from the torque.
