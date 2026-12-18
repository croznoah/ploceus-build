# h-rpi

## Problems

A reviewer passed the design.

## Answer

1. **Problems and the assumptions behind them.** The reviewer passed the design, so I don't know of a defect. These are the places where I relied on an assumption and nothing checked it:
   - **Port positions and connector sizes.** All of them came from memory of the Pi 4 mechanical drawing, for example USB-C at 3.5 + 7.7 mm from the edge and HDMI 14.8 / 13.5 mm further along. I didn't look them up, and the tool couldn't check them. If my memory had been wrong, the reference part would have been wrong in the same way, and the overlap check would still have passed.
   - **Reference-part syntax.** I guessed `part pi reference {` because no skill shows it. It happened to work.
   - **Cut boxes past the top of the wall.** For the USB, Ethernet and SD notches I cut boxes that run above the top of the wall. I assumed that would make a U-notch rather than an error. I considered building the notch from the rim downwards instead, but didn't need to.
   - **Pilot depth.** The 5 mm pilots go 1 mm into the 2 mm floor. That was deliberate, but I didn't work it out before I built it. The digest's `z 1..6` is what showed me.

2. **Whether I could see them.** The digest's landing boxes and the views confirmed that the openings line up with the connectors. Nothing could show that the connector data itself was right. The only thing that would catch that is a built-in reference model of the Pi 4 (or a documented dimension table) that I could check against.

3. **Confusing, misleading or missing docs.**
   - The system prompt says to "model that object too as a `reference` part" but never shows the syntax, and neither skill I loaded mentions it.
   - The placement skill says "A point must be on the face", but doesn't say whether the cut shape may run past the face's edge. That's the case for notches open at the top. It worked, but I was guessing.
   - The `checked:` line reported "1 pair of parts for overlap (0 overlap)". It was clear and useful.

4. **The single most useful change.** A one-line example of a `reference` part in the docs, plus a small library of common reference objects (Raspberry Pi, Arduino, standard screws) carrying datasheet dimensions. That would remove the biggest unchecked risk: board data typed from memory.
