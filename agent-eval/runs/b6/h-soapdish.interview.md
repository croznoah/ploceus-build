# h-soapdish

## Problems

A reviewer found these problems:
- judge: Base is fully flat with no feet or channels, so the slots are closed off by the counter and water pools in them under the soap instead of draining away; Soap sits flat on the slotted floor with no ribs to lift it, so its underside stays in contact with the trapped water

## Answer

1. **Flat base and closed slots.** I assumed that slots through the floor were enough to drain the dish. I thought about water leaving the cavity, but not about where it goes afterwards. A flat base on a counter seals the slot outlets, so the water can't leave the dish. I never weighed adding feet or underside channels. I told you "I didn't add feet or ridges" as if that were a minor omission, when it was the main flaw. I also didn't weigh how I placed the soap. I put the bar flat on the floor because that is the simplest place for a reference part, and I never asked whether its underside would sit in water.

2. **Not seen.** The digest said "`soap` touches `dish` over x -45..45, y -30..30, z 3". I read that as a clean fit, but it actually shows the bar in full contact with the floor. I never rendered the dish or took a `--section`, so I never saw the slot outlets sitting on z = 0. A section view would have shown it. So would a probe just below the slots, or an explicit item on my list such as "where does the water go after the slots?".

3. **Docs and tools.** Nothing was wrong or misleading. Two things were missing:
   - Step 1 of the workflow says to list what the object "has to satisfy", but it only prompts about fit, screws, stability and printing. It says nothing about function in use, such as drainage, flow or standing water. My list had no drainage item, so the checks had nothing to catch.
   - The `checked:` note says it did not check "whether it does its job". That is honest, but nothing in the tools helps with that check.

4. **Single change.** I would add a prompt to the workflow, and ideally a `ploceus-errors` or checklist skill, that asks for the functional behaviour of the thing in use. For a drain, the question would be: "Where does the liquid go? Is the outlet clear of the surface it sits on?" A cheap check would also help, such as a `check clear_below(dish.drain)` or a warning when a through-hole's outlet lies on the part's own z = 0 face.
