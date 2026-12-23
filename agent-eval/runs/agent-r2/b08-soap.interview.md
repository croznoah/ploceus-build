# b08-soap

## Problems

A reviewer passed the design.

## Answer

1. **One real problem: the drain outlets first cut only the front wall.**
   - **Cause:** I wrote `cut polygon(…, h: outer.y + 10) at row(6, pitch) along -y`, expecting it to cross the whole dish. It started at y=0 and went one way. This was mostly my mistake: the placement doc says a shape "grows from that point along the direction", but I only searched the docs in the same call as the first build.
   - **Missing message:** the build gave 0 warnings, though most of the 82.6 mm cutter was in empty space beyond the wall. It could say: "`out_y` starts inside the part at y=0 and cuts only toward -y; the +y wall is untouched. Start outside, or use `mirror y` or `through`."
   - **Missing doc:** the quick reference should say that `row`/`grid` without `on` starts at the part's origin plane, and show a cut through two opposite walls.

2. **Yes, the digest showed it.** The `out_y` line read `y -36.3..-33.5`, which is only the front wall, and that's how I caught it. An `iso-back` view would also show it. The default four views (iso, front, right, top) don't show the back wall directly.

3. **Other confusing points:**
   - **`safety_factor`:** it passed at "7.26 by hand formulas", but also said the peak stress "is at least that". So 7.26 is an upper limit, which can't prove `>= 2`. It should say "not proven" and suggest running FEA. I passed it on as "about 7", which was too generous, and I didn't check the bending of single ribs.
   - **`N0604`:** it says "needs no support", then suggests printing on the +y side (later -y) for strength. It doesn't say whether that orientation would need supports.
   - **`N0111`:** it reported four "sharp outside edges" on the ribs but no fix. I neither fixed them nor told you about them.

4. **What I couldn't write:** nothing was actually blocked. I'd have liked a direct check that water drains, such as "no upward-facing pockets", and one that an opening goes through a named wall. I didn't search for either, so they may exist.

5. **Most useful single change:** warn when a cutter starts inside a part and misses the opposite wall, naming the wall it missed. Close second: don't pass a strength check on an upper limit.
