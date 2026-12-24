# f06-geneva

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the messages should say**
- **Stepped motion:** the assembly doc says a Geneva wheel "has no line of its own yet: write the driver, and `follows` with the average ratio or its own `range`; check the engaged positions with `pose`". With `follows`, the pose check was skipped: "Give one of them; it sets the rest". The doc should say that posing both parts needs independent joints, and show an example. I had to make a temporary copy of the design without `follows`.
- **W0570:** it reported collisions that came only from the average ratio, and its fix was "make room for the motion". It should say that a `follows` ratio can't represent stepped motion.
- **`rounded_box(x:, y:, z:)`:** I guessed this from `box(x:, y:, z:)`. The error suggested `w:`, but should say to use `along -y` for an upright plate.
- **`.outer_edges`:** I made this name up. The error only said it doesn't exist; it should list the valid edge selectors.
- **`color` on a feature:** also my guess. The error listed the clauses, but should say colour is per part and how to do two-colour text.
- **`stays_upright`:** it passed a 3 N push while reporting "slides at 2.21 N". It should say that sliding doesn't count as failure, and that the weight assumes solid plastic. My first check, at 10 N, failed. I widened the base but also lowered the push to 3 N, which I should have told you.

**2. Would a view have shown it?**
- The `mechanism:` line showed the steady -0.167 ratio, and the 180° render showed the pin in its slot. Neither shows the waiting and stepping; a strip of posed frames would.
- The `stays_upright` line did show the stability problem.

**3. Other confusing things**
- With the frame missing after an error, the digest said screws "go into nothing in the design". That was only a side effect of the failed part.
- `ploceus search geneva` returned two unrelated designs instead of "no match".
- W0570 repeated nearly the same collision six times.
- Long check output was cut off in the tool result. I inferred that the hidden 0–90° checks passed from the failure count. My script also appears to have dropped the 185° pose, so "5° steps through a full turn" was slightly overstated.

**4. What I couldn't write**
- A stepped joint, or a wheel angle given as a formula or table of the crank angle.
- One gap check over a list of paired poses.
- A second colour for the raised numbers within the wheel part.

**5. The single most useful change**
Let `follows` take a formula or table, with a built-in `geneva` form, and use that motion for collisions, poses and animation. That would have removed the false warning, the temporary copy and the misleading preview.
