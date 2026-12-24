# l02-pet-tag

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Text too wide:** my first sizes ran off the disc, and at 35 mm the phone number still did. W0603 was clear and gave a size that fits. But its "largest that stays on here" ignores edge margin, and "or move it with `at`" doesn't say where. Moving the number up let me use 4.8 instead of the suggested 4.5. It could say "4.5 here, 4.8 at y: 1.5".
- **`fixed tag.body.side(-y)`:** this gave E0641. The fix covered loads ("for a load the way it pushes"), but my line was `fixed`. It should offer `fixed tag.body.side within y -20..-10`. I got that from the `within` note in my instructions.
- **Back text direction:** the shapes doc says to use `spin 180` on a `bottom` "if they come out upside down", but not relative to what. For a two-sided tag, it should say: "turned over like a page, use `spin 180`; flipped top to bottom, leave it out".

**2. What showed them**
- The top and bottom views and W0603 showed the overrun.
- The digest's "its top toward -y", with the hole at +y, showed the back text was wrong for a page turn. The bottom view alone misleads: before the fix the text looked upright with the hole below it, and the correct version looks upside down. A "turned over like a page" view would settle it.

**3. Other confusing points**
- N0760 says "a cutter reaches every face, no sharp inside corners" but names no cutter size. I saw no stroke width in the digest, so I ran about 2,400 probe points to find roughly 0.9 mm.
- The strength check said "stopped refining at 62010 tets" against an "allowance of 40000 tets". Those numbers look contradictory, and the note was cut off at "peak stress may still …".
- The studio render showed the C360 brass as grey-blue.

**4. What I couldn't do**
- I found no way to ask for the narrowest engraved stroke or the largest cutter that fits. I didn't search all the docs for one.
- I also didn't see a way to fit text to a round face with a set margin. `fit:` takes a width, not a margin.

**5. Most helpful change**
Add one digest line per engraved text: narrowest stroke, largest end mill that fits, and distance to the nearest edge. That would have replaced my probing and made the text sizing quicker.
