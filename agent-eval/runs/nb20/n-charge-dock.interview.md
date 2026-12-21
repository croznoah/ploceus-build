# n-charge-dock

## Problems

A reviewer found these problems:
- judge: Nothing holds the phone or earbud case 6 mm above the slot floor as claimed; the drop check shows both fall onto the floor (z=15); No room for an upright USB-C plug: a plug and its grip (~20-25 mm) plus the cable bend can't fit under a device resting on the floor or in a 6 mm gap, so neither device can charge while docked; No plug holder: the plug would lie loose in the 8 mm floor channel with not

## Answer

**1. What I assumed**

- **Devices 6 mm above the floor.** I placed the phone and case at z=21 and assumed that was where they would sit. Nothing in the dock holds them there. The drop notes said both "come to rest on `dock.phone_slot`", and I read that as confirmation. It actually means they fall to the floor at z=15. I never compared the z=21 I wrote with where the drop put them. I didn't consider a real alternative, such as a ledge or a plug that carries the device.
- **No room for an upright plug.** I wrote "leaves 6 mm for the plug" without checking a real USB-C plug. A plug with its overmould and cable bend needs about 20–25 mm. The 8 mm channel I cut is only a cable-sized hole, and I assumed the cable would simply route through it.
- **No plug holder.** I never modelled the plug at all. My instructions said to give the socket as a `port` and add `check plugs_in(...)`, and I skipped both. I took a hole in the floor plus a channel to be enough. I did not weigh the option of a holder or a plug stand-in.

**2. Did I see it?**

No. The renders showed gray ghost boxes floating over empty slots. I read that as "fits" because there was no overlap warning, and the 2 mm gap note looked healthy. The drop notes were the clue, and I misread them. Three things would have made it visible:
- A plug reference part.
- A `plugs_in` check, which would have failed.
- A digest line saying "drops 6 mm from the modelled position".

**3. Confusing or missing**

- The drop note reads "comes to rest on `dock.phone_slot` with its centre at (-40, 4.1, 90)". It never says that this differs from the pose I modelled. Because it reads as success, it is easy to misread.
- The line "0 overlap" and "0 warnings" feels like a pass for the design. The "checked:" note does say "whether it does its job" is not checked, but that is easy to skim past.
- I did not load any skills, including `ploceus-parts` and `ploceus-assembly`. That was my choice, but nothing prompted me to. The cut-slot syntax errors (`depth` clause, `pocket` needing `inset`) showed I was guessing.
- A reference part given a hand-written z has no way to say "this is meant to be held here". Only `dropped` does something close.

**4. Single most useful change**

Make the build warn when a reference part's modelled pose differs from where the drop test puts it. For example: "`phone` is modelled 6 mm above where it comes to rest; nothing supports it there." That would have exposed the 6 mm assumption immediately.
