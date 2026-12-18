# h-pencilcup

## Problems

A reviewer passed the design.

## Answer

1. **Problems and what led to them**
   - I never modelled a pencil as a `reference` part. I assumed a cup this large obviously holds pencils, and I knew the workflow wanted one for fits. I judged a plain cup didn't need it, and I didn't weigh the alternative. So my claim that it holds pencils up to about 190 mm is unverified. I took 190 mm from memory of pencil length, and the build never tested it.
   - I chose 80 mm across the flats and 100 mm tall with no real reasoning. It's a big, heavy cup, about 99 cm³ of plastic. I didn't compare it against a typical desk cup.
   - The rim is sharp, with no fillet or chamfer. I didn't think about it.
   - My requirements list at the top of the file is thin. The workflow asked for a real list, and I wrote two comment lines.
   - The reply said "even walls". The digest shows the walls are 3 mm across the flats but about 3.5 mm at the corners. That's close enough, but I didn't check it.

2. **Did I see them?** No. I rendered one view, a front section, and never looked at the iso view. So I never saw the hexagon from outside, the rim, or the overall proportions. The digest gave no hint, because it only reports what is modelled. A reference pencil would have given me a clearance line in the gaps note. Rendering all four views by default, instead of the single `--view front`, would have shown the proportions.

3. **Confusing or missing in the tools and docs**
   - Nothing was misleading. `pocket` on a hex top gave a hex pocket, as documented.
   - The `checked:` note says "Not checked: fit to anything not modelled…". That is honest, but it reads as a generic disclaimer, and it was easy to skip when the build said 0 warnings.
   - The workflow says to check fit against a reference part but never says when that is optional. For an open container with no specified contents, I couldn't tell whether the rule applied.

4. **Single change that would help most**
   - Make the "Look at it" step stricter in the docs or the render tool. It should ask for a short checklist reply that maps each requirement to its evidence. It should also render the iso view by default alongside any section. That would have forced me either to model the pencils or to drop the 190 mm claim.
