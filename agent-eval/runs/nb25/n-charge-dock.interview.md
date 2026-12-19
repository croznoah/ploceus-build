# n-charge-dock

## Problems

A reviewer found these problems:
- judge: Phone cable cannot be fitted: the well slopes down towards the front and meets a 9 mm-high channel to the back at a ~110° turn in only ~22x12 mm of space, so a rigid ~25-30 mm USB-C plug (at either end of the cable) cannot pass in either direction, and the solid underside gives no way to lay the cable in; Even once fitted, the phone cable would have to fold back sharply inside a 9 mm channel

## Answer

**1. What I assumed**

I treated the cable as something that only had to reach the port, and I never modelled it. The build's `plugs_in` check asked for a straight 30 mm of free space in front of the port, so I dug a well along the port's axis until it passed. That well points down and toward the front. I then joined it to a back channel that I picked only to meet the well. The route is a ~110° fold in a 9 mm-high gap, and a rigid plug can't be threaded through it. The cable also has nowhere to be laid in, because the underside is solid.

I did consider alternatives. A separate plug post inside the slot, and feet with an open groove underneath, crossed my mind early on. I dropped both because they were more work, and because the check passed once the well was deep enough. I was optimising for the check instead of for how the cable is actually fitted.

**2. Did I see it?**

No. The section view showed the well and the channel clearly. I only asked whether they connected and whether the walls were thick enough. I never asked how a cable gets in, or whether it can bend through that route.

Three things would have made it visible:
- A reference cable part, a plug plus a few centimetres of bendable lead, shown in the section.
- A check on the cable's route, covering its bend radius, how far the plug can be inserted, and whether it can be installed from the underside or the back.
- A note in the digest on the angle between the well and the channel.

**3. What was confusing or missing**

- The W0545 text says "cut room for the plug in front of the port… and a way out for its cable". That reads as "dig a straight pocket", and nothing says the cable then has to bend out of it. The check passing is easy to read as "the cable works", but it only proves the straight plug volume is clear.
- The W0543 text suggested "run a groove from it out to an edge of the underside… or bring it out through a side wall". I joined the well to a side channel without any guidance on bend radius or on how the plug would be installed.
- Placement: `at {z: 11}` on a side face takes part coordinates, but I read it as relative to the feature. The mistake only showed up as a "0.5 mm out" warning, which didn't point at the cause. W0510 "does not change the part" for a reference port was also noisy.
- The digest said the phone "does not stay… moves 4.7 mm". It gave no cause and no hint of whether that mattered, so I shrugged it off.

**4. The single most useful change**

Add a cable reference part, for example `cable = std.usb_c_cable(bend_r: 15)`. It would carry a rigid plug and a lead with a minimum bend radius. A check such as `check cable_routes(phone.usb, exit: dock.side(+y))` would then test that the plug can be inserted and that the lead can follow the channel out. That would turn "30 mm of straight room" into "this cable can actually be installed", and it would have flagged my well and channel as a failure.
