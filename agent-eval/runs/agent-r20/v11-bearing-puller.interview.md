# v11-bearing-puller

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should say**
   - **Thread in a tapped hole:** `thread(M10)` in `hole(M10 tap)` gave W0520 and W0570. The fixes offered were to move a part, add clearance or use `soft`, none of which fit. A matching thread and tap on one axis should be recognised, or the message should say "this is a thread in its tap".
   - **`accept`:** `accept W0520 screw.shank` got "matches no warning this build reports… (the warnings this build reports: W0520, W0570 screw)". That reads as a contradiction. It should say "W0520 is reported at `beam`; write `accept W0520 beam`". My final line accepts W0520 for the whole beam, so it could also hide a later beam/jaw clash. I didn't tell the user that.
   - **Face names:** I guessed `window.top` and `shank.end`, and both failed. The errors listed the right names, so each was a quick fix. "side(-y) (faces +y)" and "top (faces -z)" are still confusing.
   - **Beam chamfer against window corner:** this was my geometry mistake, and W0520 caught it once the fillet built. The edges topic could say that a chamfer clears a round of radius r only if it is at least r.

2. **What would have shown them**
   - W0570 gave the corner coordinates of the chamfer clash. The four standard views didn't show it. A zoomed section through the jaw head (`--section x=23`) probably would, but I didn't render one.
   - The naming errors needed a face list, not a picture.

3. **Other confusing or missing things**
   - The variant line said "6 not run" without naming the checks or giving a reason. I built a separate 608 copy to run the strength checks.
   - With `fixed` on the jaws, `assembly_safety` passed while its note said "`beam` on `jaw1` apart", so the contact wasn't really loaded. That deserves a warning. I tested contact in a scratch copy without those lines.
   - "tips over if tilted 3.3 deg" means nothing for a hand tool.
   - Long fix texts were repeated for each jaw and again for the variant.

4. **What I couldn't do, or found no way to do**
   - Accept an overlap between one named pair of parts.
   - Ask for full strength checks on a variant.
   - Use `fixed` in one check and real contact in another without a second file. `fixed` inside a `loadcase` might do it; I didn't try.

5. **Most helpful single change:** treat a thread in its matching tapped hole as a proper fit, with no overlap or motion warning, and report its engagement and strength. Any screw-driven tool would benefit, and the broad `accept` lines would go.
