# i03-hose-reducer

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
- **Strength check never ran.** The part is a plain round tube, but the skip message says "it is not a clean beam, plate or pressure vessel (`adapter.port_socket.side` faces several ways: a beam needs a flat end)". It should say what to write instead, such as "fix the ledge `port_socket.bottom` or the end face". I didn't try either.
- **`fine: true` made it worse.** The skip message recommends it, and the docs say "up to 20 s". On 8 cores it hit the 90 s processor limit and stopped the build. My probe in the same call also ran the check and used up most of its own 85 s, so the two commands may each have needed their own call. The message should warn "about N s of processor time; may not finish here".
- **Water note misled me.** N0702 said "14.89 ml stays after draining" and "no drain: it holds it all", and the digest said "keeps 61.7 ml of water standing". The bore is open: the probe found it empty at z 45.9, 46 and 46.1, and the digest itself says "1 hole or loop through". I believe the note is wrong, though I don't know why. I added a needless `bore` cut because of it.

2. **Would a view have shown it?** The y=0 section already showed an open bore, and I should have trusted it or probed before editing. A digest line like "open from z=0 to z=72, narrowest 23.8 mm" would have settled it. No view would have helped with the strength check.

3. **Other confusing things**
- W0510 on my extra cut said "the cutter misses the body... Check `on`/`at` and the depth". The position was right; that space was already empty. It should say so.
- `probe` runs the strength checks, though it only needs the shape. I made a copy without the load lines to avoid that.
- I found no ready pattern in the quick reference for a taper fit on a bought tube. I didn't search the full docs for one.

4. **What I couldn't do:** get a strength result for this tube with the load and support I chose. I would also have liked to state a taper fit directly, with the tube size, the play and the depth where it grips. I left out reference tubes because I expected overlap warnings, but I didn't test that.

5. **Most helpful change:** make strength checks solve simple round, hollow parts quickly, treating them as stepped tubes with a socket face as the support. Correcting the water note on through-bores comes next.
