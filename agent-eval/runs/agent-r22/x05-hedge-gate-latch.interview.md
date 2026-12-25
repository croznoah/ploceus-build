# x05-hedge-gate-latch

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Lift and slide on one part.** I found no example of a part that both turns and slides. The assembly doc has `on <parent>` for hinge on hinge, but its "bolt" is slide only. I guessed at a fake `slider` disc and it worked. The doc should say: "A part that turns and slides (barrel bolt, bayonet): put the slide on a small reference carrier, the hinge `on` it", with an example.
- **Bolt strength.** The check failed at 0.59, 1.47, 1.42, 1.85, 1.94 and 1.99 before passing at 2.11. My first support was wrong, and later peaks were reported "at a face that is held". For body and keeper the tool discounted "a clamp's rim"; for the bolt it did not, and advised "make `bolt` about 1.17× deeper". It should say "this peak is at the edge of your `fixed` area and may not be real; model the bearing instead". I replaced the clamp with a mouth reaction worked out by moments. My hand calculation, done just before the last tweak, gave about 2.4.
- **`assembles(bolt, body)`** found no way in, though turning 45° and pulling straight back works. It stopped after "97 poses in 1494 ms" despite `budget: 8 s`, then advised `budget: 5 s`. It should try the part's own joint angles first.
- **Name clash.** E0205 was clear, but the quick reference doesn't warn that a feature can't share a `let` name.
- **`print: bolt.bed`** gave E0108, "no flat face", though I had cut that flat. It had probably merged with the handle's face. The message should name that face; W0751 did later suggest `handle.side(1)`.

**2. Would a view have shown it?**
- The front view showed the front screws near the gate edge, but no message did. I noticed late, in the top section. A line such as "screw 3.5 mm from the edge of `gate`: may split wood" would have caught it.
- A stress picture marking held areas would have shown the clamp problem. I didn't look for one.

**3. Other confusing things**
- W0731 says the slot "breaks into the wall" of the bore and "the part cracks or works loose". For a bolt with a handle slot, that is intended.
- W0577 said "locked together" but tried only straight lines, although the 45° hinge was declared.
- With `throw` at 50, bolt safety fell to 1.04, though the overhang should be about the same. I never found out why and should have told you, since the parameter allows 30–60.

**4. What I couldn't write**
- Two motions on one part, directly.
- "This sequence must fail", to keep the proof that the bolt can't slide unlifted. I used scratch copies, so that proof isn't in the saved file.
- As far as I know, a one-sided bearing support for a single part's strength check. I didn't try `assembly_safety`.

**5. The change that would help most**
A joint that turns and slides, with a worked latch example including `check sequence(...)` and a "must be blocked" version. For strength, the clamp-edge warning would have saved the most rebuilds.
