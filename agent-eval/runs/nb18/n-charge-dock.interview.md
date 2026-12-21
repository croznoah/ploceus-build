# n-charge-dock

## Problems

A reviewer found these problems:
- judge: Phone's bottom edge (where its USB-C port is) rests flat on the slot floor, so there is no room for a USB-C plug; the phone can't charge while docked; Phone cable opening meets the slot's back wall beside the phone's back face, not below its bottom edge, so a cable through it can't reach the port

## Answer

1. **What I assumed**
   - **No room for a plug:** I assumed a slot floor the phone sits on was enough, and I never gave the plug any space. I said the phone should be "stood on the slot floor" and treated the USB-C port as something the cable would just reach. I did not think about a plug being about 8–10 mm tall and needing a pocket under the phone's bottom edge, or a raised ledge to hold the phone up. I didn't consider that alternative.
   - **Cable opening beside the back face:** I picked the opening's height (z 27) by rough arithmetic on where the slot's back wall was. I never worked out where the port actually sits. The port is at the phone's bottom edge, around y 17–25 and z 22. My opening starts at y 27.7, behind the phone's back face. In my reply I wrote that the opening "meets the slot just above its floor... where a plug at the phone's bottom edge would sit". I had not verified that, and it was wrong.

2. **Did I see it?**
   - **No.** The section view at x=-33 showed it: the phone ghost sits flat on the floor, and the cable opening is a separate channel behind it. I looked at the picture and read "the opening joins the slot" as success.
   - The digest showed `dock touches phone over … z 22.1..24.5` (the phone resting on the floor). It said nothing about the port.
   - I never modelled the phone's USB-C port, so nothing could check it. The instructions say to give a connector as a `port` on the reference part, and I skipped that to save effort. Doing it would have raised the W0545 plug-and-cable reachability check, which would have caught both problems.

3. **Confusing, misleading or missing**
   - The instructions say "model that object too as a `reference` part... with its connectors". The phone reference in `ploceus-parts` has no built-in connector, and I treated that as optional. A sharper warning would help, along the lines of: "a design that holds a charging device with no `port` on it is untested for cable access".
   - The tip-angle check and the "0 warnings" line read like completion signals. The digest's `checked:` note does say it didn't test "whether it does its job". That sentence is easy to skip.
   - `phone` is a plain box, so the digest cannot tell the phone's bottom edge from any other face.

4. **One change**
   - Make a `port` on a reference part required whenever the design is described as charging or powering something.
   - Alternatively, ship a phone-with-USB-C reference in `std` that already has the port and a plug-clearance zone. Then "phone in a slot" would fail W0545 automatically when the plug can't reach.
