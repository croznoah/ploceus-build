# cc11-coffee-press-screw

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should have said**
- **`M16x1.5` in `thread()`**: the error was "expected a name after `.`, found `5`". The docs say "`M8x1` for a fine pitch" but not that a decimal pitch fails. It should say: "write `thread(d: 16, pitch: 1.5, …)`". Better still, accept it, since `Tr8x1.5x300` is a catalogue name.
- **Cosmetic threads**: N0203 recognised `spindle.big` and `crosshead.nut` as a mating cosmetic pair, yet W0520 and W0570 reported the same pair as a collision. The W0520 fix ("move one, or make room") is wrong here. A matching pair should raise neither warning. I had to accept three, which could hide a real collision between those parts.
- **`big.bottom`**: I expected it to be the lower end of a cylinder added on a downward face. E0515 explained this well, but its "`big.top` is its far end" belongs in the quick reference.
- **Counterbore**: I cut a clearance hole and then a separate larger cylinder. N0201 said "from its seat, 11 mm down", but the picture drew the heads standing proud of the face. The two disagreed. The quick reference lists only `clearance|tap|countersunk|d:`, not `counterbore`.
- **Ejection ring**: my first rim left a 0.3 mm gap. W0526 found it and was clear.

2. **What would have shown them**
- The front section at y=0 showed the bolt heads, as did the ordinary front view. No digest line did; N0201 suggested they were fine.
- The rim gap was found by W0526; I did not notice it in a picture.
- The thread overlap needed no picture: N0203 already had the answer.

3. **Other confusing points**
- In both the main and heave checks, the safety factor printed was the heave one. This is documented ("a check without `case:` takes the worst"), but it made my main-case checks redundant.
- "fine FEA: the quick one could not answer" does not say why.
- My build of the full real-thread model printed nothing I could use, and I did not capture its exit code. I guessed a CPU limit. The reduced one hit my own 80 s timeout, and did list what was "not looked at".
- The digest is long; I kept filtering it with grep.

4. **What I could not do**
- Check a full turn of two real threads within the time limit.
- Declare a differential screw directly. I wrote `follows spindle ratio net / 360`, so nothing I saw confirmed that the ratio agrees with the two pitches.
- Show the ejection setup as a second arrangement of the same parts. I made an edited scratch copy with a Python script.
- I also found no check for screw torque from load and friction, so I wrote the formula by hand. I did not search the docs for one.

5. **Most useful single change**
Treat a matching pair of cosmetic threads as a real screw joint: no overlap or motion warnings, and the travel worked out from the pitches, including two threads on one spindle.
