# q11-can-crusher

## Problems

A reviewer passed the design.

## Answer

**1. Problems and messages**
- **`chamfer` without a name (4 errors):** the quick reference shows `soft = fillet outside 1.5`, but its comment then says "or fillet base.top.edges 1.5", which reads as a bare line. The error was clear and gave the fix. The reference should say "every line needs a name, fillets too".
- **Bolts placed on the wrong part:** I wrote `hardware … at ram.wrist` for a bolt that also runs through slots in both cheeks. The digest said "held by a lock nut and washer against `cheek1`, 68 mm from the face it goes in at, 48 mm of the bolt past it". The head was drawn inside, at the ram, and the nut on the cheek. The M10x55 had its nut on the near link, with 37 mm sticking out. Both were plain notes. They should be warnings: "the head sits inside the assembly; name the outermost hole".
- **`hardware` isn't in motion checks:** the docs do say so ("a `gap` or motion check does not see them"). I only found that line through grep. The quick reference should say it.
- **`std.lock_nut` with `add`:** the reason, "a standard part is a whole part", was clear, but the Raspberry Pi example did not fit. It should suggest a separate part, or `add hex(...)`.
- **`height` on a force:** the prompt says "`height 35 mm` after it when its middle stands off the face" without saying it only works for weights in kg. The error explained it well.
- **`birch_ply`:** I guessed the name before I had read the table. The build accepted `plywood` afterwards.

**2. What would have shown it**
- **Bolts:** the first front view and the N0201 lines both showed them. I fixed the slot bolts after that build, but only dealt with the link bolt two builds later.
- **Lever hitting the board, and pilots breaking into bolt holes:** W0720 and W0731 caught these clearly. They were my design mistakes.

**3. Confusing or misleading**
- **Transmission angle:** N0311 said "worst transmission angle at `link1 on ram` 0.1° … it binds there". I judged this wrong for a link driving a slide and ignored it. It seems to be measured for a different kind of linkage.
- **Can as a `soft` reference:** W0720 still said `link1` runs into it, though the ram gets there first. I had to accept the warning.
- **`assembly_safety(board)`:** it gave 1400 while "`cheek1` is nearer its limit, at 12.5". The headline should be the weakest part.
- **W0599:** "the design is a figure" makes no sense for a can crusher.
- **W0519:** it warned that nothing gets through screw holes that end in the next part, which is normal for screws.

**4. What I could not write**
- A bolt that moves with the ram and is also bought as hardware. I modelled three as reference parts, so they may be missing from the hardware list.
- A force of 250 N acting 345 mm out from a face. I used a weight in kg instead.
- A can that gets crushed during the motion.

**5. The one change**
Let `hardware` ride with a named part, for example `hardware M10x130 … through cheek[2].guide_slot, ram.wrist with ram`, and include it in motion checks. That would have removed my hand-modelled bolts and caught the wrongly placed one.
