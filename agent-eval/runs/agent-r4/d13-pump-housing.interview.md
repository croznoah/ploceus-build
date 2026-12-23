# d13-pump-housing

## Problems

A reviewer passed the design.

## Answer

1. **Problems, and what the messages should say**
   - **`ignore:` names.** The strength skip told me to write `ignore: [pilots, insert]`, and the params doc shows `ignore: [heads, label]`. That gave E0206 "unknown name `pilots`… define it first with `param`", yet the check still solved "without `pilots`". `body.pilots` worked. The hint and doc should use that form, and E0206 should suggest it.
   - **FEA budget.** It refused "about 88,116 tetrahedra" as over budget, even with `fine: true`, but solved 110,000–117,000 on other versions. It also suggested `ignore: [room]`; I didn't try it, but `room` is the main cavity, so I'd expect that to fill the box. It should suggest only small details and give a consistent limit.
   - **Heat on a face.** `heat 2 W on board.pcb.top` gave 97 °C, then 219 °C after I changed the housing. I took the spike for a grid artefact, but didn't prove it. The result should warn when a peak depends on the grid.
   - **Blocked airflow.** My solid pump cradles choked the flow. The digest gave air temperature and openings, but never said "intake blocked by `body.low`".

2. **What would have shown it**
   - The `z=84` section showed the cradles filling the pump side. I saw it and missed what it meant for airflow. An airflow view or a "narrowest passage" line would have caught it sooner.
   - A temperature map would have helped judge the 219 °C spot. The other two were message problems, so no view would have helped.

3. **Other confusing or missing things**
   - For the cover screws, one note says they "thread into" the inserts, while another says "bites into nothing in the design".
   - "Only the first 4 parts held up by others are let go" leaves the rubber parts unchecked.
   - The warning that the rubber caps come within 10 °C of softening was buried in a long heat note. I reported their temperature but didn't add the suggested check.
   - The docs' worked electronics case uses a fan. I found no fanless example, nor advice on choosing a board temperature limit. I set 85 °C, then raised it to 105 °C when it failed.

4. **What I couldn't do**
   - Check vibration or noise isolation: I found no check for rubber stiffness, resonance or sound, though it was a main requirement.
   - State "no hard contact between pump and housing, or housing and wall" as one check. I used gap checks for the pump and only a dimension for the wall.

5. **Most helpful single change**
   - Add a vibration-isolation check that traces hard contact paths and estimates the mount's natural frequency. For quick value, fix the `ignore:` hint first.
