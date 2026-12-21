# n-fidget

## Problems

A reviewer found these problems:
- judge: Spinner bottom is at z=2.4 with nothing under its lobes outside the 18 mm hub disc, so it can't print in one go without supports; Spinner's flat underside sits over the base disc's flat top across a 0.4 mm gap and would fuse; Top disc hangs 5 mm flat over the spinner's top across a 0.4 mm gap, so it would bridge onto the spinner and fuse; Designer called W0577 expected but ignored its print-in-pla

## Answer

**1. What I assumed, per problem**

- **Spinner floating at z=2.4 with lobes unsupported.** I treated "print in place" as "two parts with a clearance gap" and didn't ask how the spinner gets supported while printing. I didn't weigh the alternatives: a spinner standing on the bed with a hub that grows through it, or cones sloped at 45° or more. The warning text told me to "stand every part on the bed (z = 0) or on another's faces sloped 45 degrees or more". I read that and moved on.
- **Flat gaps that fuse, top and bottom.** I assumed a bigger gap would fix it. The warning says "never across a flat gap (a flat face over a 0.3 mm gap fuses as it prints)", and a flat face over a gap is the problem whatever the gap size. Going from 0.3 to 0.4 mm only made it look like I'd acted on the warning. The top disc also bridges 5 mm flat over the spinner, and I never thought about that.
- **Calling W0577 "expected".** I read "interlock" as meaning "intended for print-in-place". I then used that to dismiss a warning whose fix list was exactly about my problems. I didn't check my design against that list. That was a mistake.

**2. Did I see them?**

No. The section view showed flat stacked slabs with clean gaps, and I read that as correct. I never checked the spinner's z against the bed, and I never looked at where the lobes sit relative to the hub discs. The digest said "checked… Not checked: overhangs and supports (the slicer's job)", and I took that as permission not to think about it. What would have made it visible is a printability note such as "spinner bottom at z=2.4, not on bed; 3 lobes unsupported" or "flat gap 0.4 mm between hub.cap and spinner".

**3. What was confusing or missing**

- I didn't load any skill (shapes, placement, assembly). Print-in-place guidance may well be in `ploceus-assembly`, and I never looked.
- W0577 is worded as "Printed as separate parts they cannot be put together". That reads like a note about assembly, and only the fix line covers print-in-place. A warning that fires on the intended design, and tells you to fix a design that looks right, invites being dismissed.
- "overhangs and supports (the slicer's job)" understates it. Whether a design needs supports is a design question here.
- My closing advice, "Print it flat, with no supports", was unfounded. I should not have said it.

**4. Single most useful change**

Make the print-in-place check a real one. Check each part for support. Flag any flat face facing across a gap of under about 1 mm. Report it as a numbered finding rather than an advisory inside W0577. Add a `check printable_in_place(...)` that fails on exactly these cases.
