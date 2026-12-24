# q06-snowman

## Problems

A reviewer passed the design.

## Answer

**1. Problems, and what the messages or docs should have said**
- **Second scarf tail came out ragged.** I wrote `box(7.5, 30, …) along [0.5, 0, -1]`, and its width and depth landed the other way round from the upright box beside it. The placement doc gives the rule for `along ±x`. I only skimmed that file with `grep` and saw no rule for slanted directions, so it may be there. The feature line should say "w runs along y, d along x/z".
- **W0514** was the first clue, but it blamed the spacing: "the copies run into each other". It should add which way each copy's width runs.
- **W0530 (thin scarf edge)** gave the place, but its fix was only "make it 1.2 mm or more". The cause was the tail's flat side running almost parallel to the ball. It should say "these faces meet at a sharp angle; turn or trim one". My first repair missed this, so it took two.
- **W0520 (crush ribs)** suggests moving a part, or `soft`, shown only on a reference part. Neither suits ribs meant to squash, so I had to accept the warnings.
- **W0755 and W0754 conflict.** After I added the suggested 0.4 mm chamfer to the buttons too, they got the "too small a foot" warning. The nose, 26.8 mm tall on 26 mm², got none, while a 6.6 mm button on 19.3 mm² did. The rule should be stated.

**2. What would have shown them**
- The front studio render showed the ragged tail. The first four-view picture already hinted at it, but no digest line did.
- The scarf-only render, right view, showed the badly wrapped tail. The `min_wall` check caught the thin edge.
- Nothing shows how well the pegs grip.

**3. Other confusing or missing things**
- `ploceus docs printing` holds the fit classes, but "printing" isn't in my instructions' topic list.
- The digest says "only the first 4 parts held up by others are let go each build", so the small parts weren't checked for staying on.
- I guessed at `--set play=0.05` to try other values. The last line, all I printed, didn't say whether it was applied, so I can't claim those variants were tested.

**4. What I couldn't write**
- A deliberate press fit with ribs, with a check on its grip or push-in force. I placed the ribs by hand with trigonometry.
- I also found no simple way to lay a strip of even thickness over a ball. I cut it from boxes, a revolve and a sphere.

**5. The single most useful change**
A built-in press-fit peg and socket: one line that makes both sides with crush ribs, counts the overlap as intended, and estimates the grip. No-glue, multi-colour prints depend on it.
