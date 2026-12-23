# a01-shelf-pins

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Strength check, the serious one.** `safety_factor(pin) >= 2` passed at 13.8 (18.8 in the final design). The same line said "at a sharp inside edge… FEA shows 34.7 MPa and rising" and "the figures here are away from it". That edge is the peg root, where this pin would break. My hand calculation gave about 1.5 at the same 5 kg load. The check should not give a plain pass there. It could say: "not settled: the peak is at the peg root; nominal bending there is 29 MPa, safety factor about 1.5".
- **Fillet on two edge sets.** I wrote `fillet edges(…), edges(…) 2` and got E0101 "expected a value, found `,`". The fix line, "several values go in a list", was right and solved it in one go. The quick reference in my instructions has no example of the list form.
- **Overhang warning W0751.** It asked for support under a strip about 0.5 mm wide per side. I judged that printable and accepted it, but have not test printed it. Its fix (chamfer or 45 degree slope) doesn't suit a round peg lying on the bed. It should give the overhang's width and mention a larger flat.

**2. Would a view or line have shown it?**
- **Strength:** the digest did show it, but deep inside a very long line that starts with "pass". A stress-coloured view or a short "weakest section" line would be clearer. I didn't check whether a stress view exists.
- **Overhang:** N0604 gave the area and position, from which I worked out the width.
- **Fillet:** no view needed; the error was enough.

**3. Other confusing things**
- N0103 says "material PLA" although the part is PETG. It should say which one the checks use.
- `render` repeats the whole build digest, so build plus render printed everything twice.
- When the render failed, the tool still showed the old `o.png`, which could pass for the new design.
- N0102 "stands on the table" means little for a part that hangs in a hole.

**4. What I couldn't write**
- "Print four". One search of the docs found no quantity setting, but I didn't look further, so it may exist.
- A peg held in a hole with the plate only pressing on the panel. I used `fixed pin.peg` and didn't search for a contact support.

**5. Most helpful single change**
Make `safety_factor` fail or report "not settled" when the highest stress is at a sharp corner on the load path, and give the nominal stress at that section.
