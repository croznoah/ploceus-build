# n01-plant-label

## Problems

A reviewer passed the design.

## Answer

There was one real design problem, and I fixed it before replying. The rest was friction.

1. **Problem: names too low on the sign.** In my first build, the tails of y, g and p came within about 1.8 mm of the lower edge, including the 0.6 mm chamfer. The build gave 0 warnings.
   - The text doc says "`size` is the height of the capitals, centred on the point it is placed at". It should add: "The capitals are centred; tails hang about 0.3 × size lower, so allow for them."
   - W0603 is described as firing when text "runs off its face". A note for text very close to an edge would have helped too.

2. **What showed it:** the front render, and the `name` line in the digest (`z 111.76..130` on a sign starting at z 110). I had to do the subtraction myself. "Nearest edge 1.8 mm" on that line would show it directly.

3. **Confusing or missing:**
   - The safety factor message says "carries all the load, more than FEA shows beside the sharp edge there". I couldn't easily tell which method gave the 2.76. "Beam formula used, because it gives the higher stress" would be clearer.
   - N0102 says "stands on the table" about the tips of stakes that go into soil.
   - Nothing commented on raised letters in the same colour as the sign. The studio render showed how faint they are, and I could only suggest a filament change in my reply.
   - The material lines I saw gave strength, stiffness, density and temperature, but nothing on sunlight. I filtered that output, so it may be elsewhere. I chose ASA from general knowledge.

4. **What I couldn't write:** I knew of no way to say "stuck in soil", so I used `fixed` on the front and back faces of the buried 70 mm. That treats soil as rigid. I'd also have liked to state the letter colour or a filament change at 4 mm, but I didn't search the docs for either, so they may exist.

5. **Most useful single change:** have the digest give each text's margin to the nearest edge of its face, tails included, with a note when it is small.
