# h-rpi

## Problems

A reviewer found these problems:
- judge: USB/Ethernet edge uses the Pi 3B+ layout: on a Pi 4 the Ethernet port is next to the GPIO header (+y) and the USB stacks are at y≈-1 and -19, but the case puts Ethernet at y=-17.75 and USB openings at y=+1/+19; On a real Pi 4 the middle USB stack is about 1.25 mm off its opening and partly blocked by the wall; the Ethernet jack sits behind a narrower USB-sized opening; The reference board model co

## Answer

1. **Port layout.** I wrote the port positions from memory of the Pi 4 and never checked them against a datasheet. I was unsure which side the Ethernet jack sits on. My working note said "I recall ethernet at bottom right… Go with…", and I picked one layout. I did not weigh the Pi 3B+ arrangement (Ethernet at the bottom of the right edge) against the Pi 4 arrangement, and that is what the reviewer found. The Pi 4 has Ethernet next to the GPIO header, so the Ethernet jack and the USB stacks ended up in the wrong places. I also made the Ethernet opening narrower than the jack, and the middle USB stack is off its opening.

2. **Seeing it.** No. I built the reference board from the same remembered positions, so the "no collision" result and the renders only showed that the case matched my own model. In my final reply I said the render showed the connectors lining up with their openings. That was true but circular, and it overstated the check. Only an independent source, such as a datasheet drawing or a library part, would have exposed it. I did flag in the reply that the positions came from memory, but I should not have called the fit verified.

3. **Docs and tools.**
   - The `ploceus-params` skill says to give a reference part "its holes and connectors where its datasheet puts them", but nothing in the tools or docs supplies a datasheet or a standard board. That pushes the agent to guess.
   - The shapes table lists `M2.5`, but `hole(M2.5 tap, …)` failed with "expected a name after `.`, found `5`". That message gave no hint that the cause was the screw-size spelling. I fell back to `d: 2.2`, which is not the table's 2.05 tap diameter.
   - I ran the build a second time without having changed anything. That was my mistake, not a tool problem.
   - The digest's volume after each feature is cumulative, so lines for reference parts like `usb1` show growing volumes that look like errors.

4. **Single change.** Add a small library of standard boards and parts, including a Pi 4 reference part with verified holes and connectors. Failing that, a documented, prominent way to say where a reference dimension came from, with a warning when it is unsourced. A second, smaller fix is to make `M2.5` parse as a screw size.
