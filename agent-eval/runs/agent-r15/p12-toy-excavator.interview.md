# p12-toy-excavator

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should say**
   - **Tipping:** no message said the toy would nose over. The only clue was the `balance` note (N0703), which gives a centre of mass about a joint axis and talks about "at 600 rpm it shakes its bearing". It should say: "with the arm out, the centre of mass is past the front wheels: it tips".
   - **Bucket hitting the wheel:** W0570 moves one joint at a time, and N0313 only tries several joints "at their ends at once". Neither covers poses in between or says whether the pose is below the table. I wrote my own script for that, and it only covers the cab facing straight ahead.
   - **Click bumps:** W0570 treated an intended detent as a collision. After one build, N0591 said `accept W0570 boom` "is no longer needed". I deleted the accepts and the next build warned again. I don't know why it varied; N0591 should not appear if the motion check was incomplete.
   - **Teardrop holes:** W0753 says "add `print: teardrop` to `axles = cut hole(…)`". I put it at the end of the line and got "`print` is not a clause". The error should say "write it inside the brackets: `hole(d: 5, print: teardrop)`".

2. **Would a view or digest line have shown them?**
   - **Tipping:** N0703 did, once I read the full text and did the sums. A side view with the centre of mass and wheel contacts marked would show it at once.
   - **Bucket:** a posed side view shows it, if you guess the right pose.

3. **Other confusing points**
   - W0577 says snap pins "can only be printed together", which is wrong for split pins. I needed five accepts.
   - W0751 called a groove roof "held at one end only", though it has a wall along both sides.
   - Long notes are cut off with "[more: --detail …]", often just before the useful part.

4. **What I could not write**
   - Infill per part. The 60% for the cab and chassis is only a comment, so no check covers the tipping. The 70 g bucket limit is my hand estimate, with the cab's weight scaled from the chassis.
   - A click joint with a holding torque. That the clicks hold the arm is also a hand estimate.
   - Checks for small parts and for finger gaps through the whole motion.

5. **Single most useful change:** a check that tries all joints together through their ranges, above the table, and reports the worst tipping margin and the smallest gap between moving parts. It would have caught both main problems.
