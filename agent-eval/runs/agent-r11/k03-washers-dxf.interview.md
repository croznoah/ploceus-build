# k03-washers-dxf

## Problems

A reviewer passed the design.

## Answer

1. **Problems**
   - **`part washer material steel cut {` failed with E0108.** This came from the quick reference: "modifiers: made: machined|sheet|cut|moulded|cast|printed". I read the `|` list as bare words, though `made:` belongs to all of them. The error message did list `made: machined` (or sheet, cut, ...), so the fix took one try. It would be better if it began with "write `made: cut`". The reference should show a whole line: `part washer material steel made: cut {`.
   - **`--look out.png --dxf dxf` together wrote the PNG but no DXF.** The digest said "wrote out.png" and nothing about the DXF. The same command without `--look` wrote it. I ran each form once, so I infer that `--look` suppresses the export. The usage line shows both flags as combinable. Either write both, or say "`--dxf` ignored with `--look`". My `ls` and `grep` caused the exit code 2 there, so I can't say what the build itself returned.

2. **Would a view or digest line have shown it?** No render would, as the geometry was right. For the DXF, the missing "wrote dxf/washer.dxf" line was the only hint in the digest; I noticed because I listed the folder.

3. **Other confusing points**
   - "Only .weave files outside ideas/ are saved" is clear, but the user asked for "just the file" for laser cutting, which probably means a DXF. The instructions don't say how to deliver an export, or what to tell the user.
   - The CLI list in my instructions leaves `--dxf` out of `ploceus build`. I found it through `ploceus docs cli`.
   - The E0108 fix text is one long sentence covering every modifier, and it is printed again, cut short, in the `end:` line.

4. **What I couldn't do:** hand over the DXF itself. The user has to run the export command. The language had everything this part needed.

5. **Most helpful single change:** let exported DXF files be saved to the user's folder, and make `--dxf` work with `--look`. For a laser-cut part, the DXF is probably the file the user wants.
