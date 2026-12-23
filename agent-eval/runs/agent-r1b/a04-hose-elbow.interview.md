# a04-hose-elbow

## Problems

A reviewer passed the design.

## Answer

1. Problems, in order:
- **Trig on an angle param.** I wrote `sin(turn deg)` and got E0314 "`sin` takes a number". It doesn't say which unit a plain number is read in, and shows no fix, though the digest promised "each with its fix under `problems`". Suggested: "`sin` takes a plain number in degrees: write `sin(turn)`". I dropped `deg` on a guess, and the 60° render confirmed it. I hadn't looked for trig in the docs, so they may cover it.
- **Strength check never ran.** The first skip said "ask for it with `fine: true`" and estimated 19,850 tetrahedra. With `fine: true` it estimated 86,588 and gave up. The first message should have said that fine wouldn't fit either. The advice "a larger radius there (wider facets), or a chamfer" makes little sense for a smooth swept duct.
- **W0546 on the duct.** It treated an open air passage as a pocket that holds something. The suggested checks only restate current sizes, so they'd prove nothing. It should offer "if this is a passage for air or chips, accept it", or recognise a bore open at both ends.

2. The section view at y=0 showed the bore and shoulder well, and the N0604 line showed the support needed inside the bore. No view showed the trig or FEA problems; only the messages did.

3. Also confusing:
- `gap(elbow, tool_port) >= 0` passes when the parts touch, so my check proved little. The message did point to `seated` and `clearance`, and I didn't switch.
- N0604 suggested `print: -x` in one build and `print: -y` in the next, after only a small chamfer change. Neither mentions that a round tube lying on its side has little bed contact.
- N0103 says "material PLA" although the part is PETG.
- "untested: nothing is modelled in `elbow.outlet`" stayed after I accepted the same point for the duct.

4. I wanted to set a print tilt, such as 30° about y, and have overhangs checked there. I found only `print:` sides, `flipped` and `auto`. So my advice that the bore needs no support when tilted is my own geometry, not a tool result. I also wanted a check for a smooth bore: no steps facing the flow, and a minimum bore along the path.

5. Most helpful: let `print:` take a tilt angle, and have `print: auto` try tilted poses, favouring no support inside bores. For the language's simulation side, a shell model for thin curved tubes would come next.
