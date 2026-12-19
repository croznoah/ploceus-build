# n-charge-dock

## Problems

A reviewer found these problems:
- judge: The phone rests on the slot floor with its port about 9 mm above the cable channel floor, so a USB-C plug (about 20-30 mm long with its grip) can't fit under it or connect.; The earbud pocket floor is only about 17.5 mm above the channel floor, too short for a USB-C plug plus the cable's 90-degree bend inside a 7 mm tall channel.; The cable channels are closed and only 14x7 mm, so a stiff plug abo

## Answer

1. **What I assumed.**
   - **Plug fit, all three problems.** I treated the plug as a thing that "drops through a hole" and never modelled it. I never wrote out a plug and cable envelope: a USB-C plug is about 20–30 mm long with its grip, and the cable has a bend radius. A 7 mm tall closed channel can't take that, and neither can the 9 mm drop under the phone's port or the roughly 17 mm under the pocket floor.
   - **Where the phone's port sits.** I never worked out that the phone's port is above the slot floor, as the dropped phone's 11.3 mm lowest point suggests.
   - **Alternatives.** I thought briefly about open channels on the top face. I dropped them because they showed up as W0546 pits and the 1.5 mm wall failure. I did not think about a plug-sized pocket, or an open back or underside cable route.
   - **Skipped reference.** The prompt told me to model the connector as a `reference` part and use `port`. I skipped that for the phone and the case, and the port-reach check never ran.

2. **Did I see it?** No. The digest said 0 warnings and the checks passed. The section view showed the channel as a thin sliver, and I read it as "cable goes out the back". Nothing in the output compared the channel size with a plug. A plug reference part, or a `port` with its reach check, would have shown the failure.

3. **What was confusing or missing.**
   - **No test of cable access.** The digest said "Not checked: … whether it does its job", and the build was green. That reads as success when it only means the geometry is valid.
   - **Unmodelled plug.** The prompt says a `port` build "checks that a plug and its cable can reach it", but I wasn't forced to add one. I left it out and nothing complained.
   - **`tilt` direction.** `tilt 12 toward +y` leaned the phone forward, and I only caught it by sectioning. The docs didn't say whether "toward" refers to the top or the bottom of the cut.
   - **Slot coordinates.** `body.side(+y) at {x:…, z:…}` and "through wall" cutting the whole part were undocumented in what I read, and I learned them by trial.
   - **Dropped phone.** The phone's odd z range and port height weren't surfaced in the digest.

4. **Single change.** When a design has a device connector, have the build require or auto-add a standard USB-C plug-and-cable reference at each port, and warn "W: no clearance for plug at <feature>" when it doesn't fit. Even a default warning on closed channels under about 15 mm would have caught all three problems.
