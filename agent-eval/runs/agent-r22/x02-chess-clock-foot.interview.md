# x02-chess-clock-foot

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **Short screw:** my first M4x16 had only 7 mm of thread in the board. W0582 caught it, and a longer screw fixed it. However, it said "in plastic a screw wants about twice its diameter", and the board is `material wood`. It should name the real material and say that M4 machine threads hold poorly in bare wood, so use an insert or a wood screw. With M4x20 the warning went away and nothing mentioned wood, so I raised that in my reply from my own knowledge.
   - **Fixed height check:** I wrote `check height(foot[i]) == 12` beside a `foot_h` parameter, so changing the parameter would have failed the check. That was my slip, and I corrected it. A note such as "this check repeats the value of `foot_h`; write `foot_h`" would help.

2. **Would a view or line have shown them?** The `y=-70` section showed the short screw, and the N0201 line gave it as "thread 7 mm into `board`". No view or digest line I saw showed the wood thread problem. The fixed 12 was only visible in the source.

3. **Confusing or missing**
   - N0305 said "`foot2` with `board` on it falls over as it stands", and the same for feet 3 and 4. The board rests on all four feet, so this is misleading. It should judge them together.
   - The bill of materials lists "M4x16 countersunk socket screw" four times instead of "x4".
   - The digest is long for four identical feet: the checks and several notes repeat for each one.

4. **What I couldn't do:** I didn't hit a syntax limit. I didn't find a way to state the tape bond or check grip against sliding, which was the user's actual complaint, but I didn't search the docs for either. My load case holds the whole top face fixed and only presses straight up, so it says nothing about sliding.

5. **Most useful single change:** make the screw check depend on the material it threads into, with wood-specific advice and a ready-to-paste insert or wood screw line. After that, a simple sliding check using friction and a sideways push.
