# y09-mower-blade-adapter

## Problems

A reviewer passed the design.

## Answer

**1. Problems**
- **Boss under a flange:** I wrote `cut hole(d: 10) on pilot.bottom` and got E0515. The message and fix were clear. The quick reference lists `.top` and `.bottom` but never says that a feature grown down has its far end at `.top`. It should.
- **Turned and slotted features:** `makeable(hub)` failed on the relief groove ("no straight cutter reaches") and the keyway ("0.4 mm radius 30.5 mm deep"). Both are ordinary lathe and slotting work. The fix, "a radius of 6.5 mm or more", makes no sense for a keyway. It should offer inside grooving, and broaching or slotting. I dropped the hub from that check and accepted the two warnings.
- **Strike result:** the digest gives 31.935 kN over 48.6 mm², about 657 MPa, yet reports a 241 MPa peak and a safety factor of 3.08. I don't know why they differ. It should say if stress at the loaded face is left out. My reply gave the 650 MPa separately, but did not mention the note "peak stress may still change".
- **Shaft pushing back:** `load … on hub.bore.side toward -x` was reported as "along the face: it drags on it and does not push into it". That is unclear for a full round bore. It should name a way to write a bearing load on half a bore.

**2. What showed them**
- The `loads` block, set beside the check line, showed the pressure mismatch. No line compares the two.
- The y=0 section showed the groove and bolts well. My zoomed x=0 section missed the keyway; that was my framing.

**3. Other confusion**
- W0544 worried that "fingers cannot get beside it to lift it out", about a shaft key.
- An overlap of only 0.147 mm³, from sharp key corners against the slot's rounds, got a full W0520. The size helped, but a "corners only" hint would be better.

**4. What I could not write**
- I found no catalogue entry for a 3/16 key or a 3/8-24 hex bolt, so both are quoted text and hand-drawn references. Their fit and thread engagement were not checked as hardware.
- I saw no keyed-shaft feature or impact check in what I read. I worked out the key's breaking load by hand.

**5. The one change**
Add a keyed-shaft feature: `cut keyway(3/16, …)` with standard sizes, a matching key in the catalogue, slotting accepted as a process, and a check for key shear and slot-wall pressure.
