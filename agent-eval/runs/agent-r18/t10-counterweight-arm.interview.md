# t10-counterweight-arm

## Problems

A reviewer passed the design.

## Answer

**1. Problems and what the message or doc should have said**
- **A `let y` inside a `for` broke `along -y`, `along +y` and `print: -y`.** I got "unknown name `y`" on some lines, "`print: -y` is not a side" on others, and "got a number" on `along`. The `print` one was worst: its fix was "`print: -y` (the -y side on the bed)", exactly what I had written. It should say: "`y` is a `let` on line N and hides the axis; rename it". Better still, refuse `let y`.
- **My function `path(...)` hid the built-in `path`.** The error was "`path` needs `a`", with the fix "it takes: ax, az, a". It should say that my function hides the built-in.
- **Skipped balance checks.** The message was "cannot use `<=` on a quantity in rad^2 and a plain number". The cause is that `atan2`/`asin` return angles, so `x*pi/180` still carries radians. The params text I read lists the functions but I saw nothing on this. It should say: "for arc length write `r*angle*pi/(180 deg)`".
- **Two closed loops in a row.** W0722 said "2 motion(s) … free: something in it flops". Nothing flops: the arm has several independent inputs. I replaced the closing joints with `follows … ratio -1`, which means the tool no longer proves that the ties hold the head level. That comes from my ratios. My reply said I had "checked" level, which was stronger than that deserves.
- **`pose: "link1={a}"` in a loop was skipped**, though text elsewhere takes `{…}`. `min`/`max` worked.

**2. Would a view or line have shown it?**
- Mostly no: these were language errors, and the error text was the only place to see them.
- The spring's loop facing the wrong way showed up only indirectly, as W0520, W0581 and W0584. A zoomed section would have shown it.
- The motion note says "nothing stops it at -40° or 40°" for `link2`, yet my gap checks show the tie 0.25 mm from the link there. The note seems not to count parts that follow the joint.

**3. Other confusing or missing things**
- The digest printed whole expanded formulas for my balance checks, cut off before the value. It should print the check as written, then the number.
- `mast.main` under a 12 N·m torque gave a safety factor of 1.37. I replaced the torque with a pair of forces I judged more realistic, and it became 3.92. Advice on loading a pivot plate would help.
- The N0311 note said `link1` "ranges -3.8° to 1.7°" when `link2` drives. I never found out why.
- The `inspire` search for a sprung desk arm returned a wave-shaped fin and a lantern.

**4. What I could not write or do**
- A cord or spring that stretches and wraps as the joint moves. My cord is drawn for one pose and is wrong in the others.
- A spring between two parts, with a check that the arm balances. I found only `holds_at` with a torsional `spring:`, so I wrote the formulas by hand and searched for sizes in Python.
- `mass(part)` in a `param`, or so I assumed; I did not try it. I typed the masses in by hand, so they will not follow a design change.

**5. The single change that would help most**
Add a tension spring or cord element between two points on moving parts, with an optional roller, and a check for leftover torque over the joint's range. For a smaller fix, make name-hiding errors name the `let` responsible.
