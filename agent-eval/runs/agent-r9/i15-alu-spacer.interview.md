# i15-alu-spacer

## Problems

A reviewer passed the design.

## Answer

There were no errors or warnings, and the first version built. The problems were in the drawing and in handing it over.

**1. Problems**
- **Bore chamfer callout:** the sheet says "Ø12 H7 (+0.018/0) THRU / CSK Ø13 x 90°", but the bore is chamfered at both ends. It should say "CSK Ø13 x 90° BOTH ENDS", or "2x 0.5 x 45°" like the outside edges. "CSK" also suggests a screw head, when this is only an edge break. I had to ask the user to tell the shop.
- **Delivering the drawing:** the user asked for a drawing, but my instructions say "Only .weave files outside ideas/ are saved". The drawings skill says "Send them all" and "Look at the PNG before you hand it over", but not how to hand it over. It should say that drawings aren't kept, and give the command for the user to run.

**2. Would a view or digest line have shown it?**
- The drawing PNG showed the callout problem, because its front view has chamfers at both ends. The digest listed `lead` and `lead2` correctly, but nothing compared them with the callout.
- No render would show the delivery problem. A line after "wrote drawing.svg" could say the file isn't kept.

**3. Other confusing or missing things**
- The making note reads like milling: "held 2 ways up, cut from +z, -z; a cutter reaches every face". It also says "1 hole a drill makes", but a drill alone won't normally hold H7. It should mention reaming or boring.
- The fit table pairs H7 with g6 or h6 shafts. It doesn't say what to do when the user only says "a 12 mm shaft", which is the usual case. I gave my own advice on measuring it.
- The sheet is marked "3RD ANGLE" alongside ISO standards. Many ISO-country shops expect first angle, and I saw no option for it in what I read.
- The isometric view has a thin vertical line on the round side. It looks like a cylinder seam, and could be mistaken for a real edge.

**4. What I couldn't do**
- Save the drawing in the user's folder.
- State that the part is turned: the listed `made:` choices have `machined` but no `turned`.
- I would also have liked a section view on the sheet, since the bore shows only as hidden lines. I saw no option for one in the docs I read.

**5. The one change that would help most**
Keep the output of `ploceus drawing` in the user's folder. After that, fix the callout for holes chamfered at both ends.
