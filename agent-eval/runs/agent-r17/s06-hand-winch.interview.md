# s06-hand-winch

## Problems

A reviewer passed the design.

## Answer

**1. Problems and the messages behind them**
- **Crank hit the pawl pivot's nut.** W0570 caught it, but only on the second build. On the first, the shortened W0570 I saw named only the pawl. It should list every part hit, before any detail. It also worked only because I drew the nuts as reference parts: the docs say of `hardware` that "a `gap` or motion check does not see them".
- **Level 22 mm bearing seats.** W0753 says "turn the part so the hole stands upright, or make it 10 mm or less". Neither suits a bearing in this frame. It should suggest a 45-degree roof above the seat. `print: teardrop` is for "Plain holes only", so I drew the roof by hand.
- **Pawl release test.** I included the design in a scratch file and gave the pawl a free hinge, and got E0720, "repeats its first... closes no loop". It should say that the include brought in the `follows` line, and how to replace it.
- **Pivot nut in the back ridge, a floating pawl hub, a weak crank.** W0520, W0751 and the failed strength check were clear.

**2. What would have shown them**
- A front view with the crank posed at about 240° would show the nut collision. The first build's `--detail crank` might have too; I didn't open it.
- The posed section at `y=-22` did show the release stop, but I judged contact by eye.

**3. Confusing or missing**
- Printing whole skill files gave "…truncated…" and lost the beginning. The instructions say to read sections, but give no output limit.
- N0311 says the pawl follows "in steps: 0° on for each turn", which reads as if it doesn't move.
- N0703 treats the pawl as a rotor: "it spins: unbalance". Its gravity torque was useful, though.
- Variants say "3 not run" without giving a reason there.
- W0577 needed three `accept` lines for ordinary rods with nuts on.

**4. What I couldn't write**
- A ratchet joint. I worked out the pawl lift in Python and pasted in a table that is only right for this tooth shape and count, though `teeth` is a param.
- Checks that the pawl holds under load, falls back when released, and stops before tipping over. No check I found does this, so those rest on my own sums and one render.
- A rod with nuts at set positions that motion checks can see.

**5. Most helpful single change**
Add a `ratchet` joint that works out the lift from the two outlines. It should also check holding direction, drop-back and release travel. "Must not run back" was the key requirement, and no check in the file proves it.
