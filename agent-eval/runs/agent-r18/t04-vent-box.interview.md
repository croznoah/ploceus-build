# t04-vent-box

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **False strength pass.** I wrote `rests lid.body.bottom`, meaning the rim. The rib tips lay in the same plane and had merged into that face, so the ribs were propped up too. `assembly_safety(lid)` passed at 12.4. No message warned me. It should say something like: "`rests` face includes the ends of `ribs_x`, `ribs_z`; the load goes straight into this support". It should also warn when a part in an assembly check has its own `rests`, because that bypasses the part beneath it.
- **Lid on its rim never solved.** The skip said "the run is too large for this budget". With `fixed` corners instead, a 101,600-element run took 2.6 s, so I suspect the push-only contact is the expensive part. The message should say whether it is contact or mesh size, and suggest a workaround. It also advises `fine: true`, while the log already said "fine FEA of `lid` … gave no result", so I couldn't tell whether that would help.
- **`include` and `use`.** I used only `include` and got "unknown name `push`". The error's fix was clear. The instructions join the two with "or"; they should say "use both if you need parts and params".

**2. What would have shown it**
The `loads` block did: the rest area was 4,079 mm², against 737 mm² for the rim alone. It printed as an ordinary line, after the passing check. A render with supported faces coloured would have made it obvious; I didn't look for one.

**3. Other confusing things**
- N0301 said bending the lid "strains it about 0%", while N0307 gave 0.45–0.54% for the same hooks.
- The four-corner failure advised making the lid "about 1.56× deeper", though I judged that peak to come from my artificial clamp.
- "not simulated: the build was stopped first" doesn't say which check used up the time.
- Reading 30,000 characters of the params doc lost its beginning to "…truncated…".

**4. What I couldn't do**
- Get a finished solve of the real lid on the real box. My 2.7 comes from a scratch stand-in without hooks, guides or chamfer. Its note also said the "peak stress may still change", which I should have told the user.
- I found no check for the gap between lid and board under load, so I typed the 0.77 mm sag in by hand. It will go stale if the ribs change.

**5. Most helpful single change**
Make a lid resting on a thin-walled box solve reliably within the budget, and report the loaded gap to other parts. If only a warning is possible, flag supports that catch unintended features, since a false pass is worse than a skip.
