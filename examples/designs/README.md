# Ploceus form studies

Each of these small scripts demonstrates one construction principle. The CLI embeds them at build time. Ask for two related examples with `target/release/ploceus inspire "cat phone stand" refs.png`. It prints the source and draws the solids above their front and right silhouettes. Each column is fitted independently.

![Twelve studies in alphabetical order](library.jpg)

| Study | Try this | What to resolve in a product |
|---|---|---|
| [Arc](arc.weave) | A spline between two straight mounting surfaces | Fasteners, loads, print direction |
| [Bridge](bridge.weave) | A constant section swept through two bends | Finger clearance and screw engagement |
| [Fin](fin.weave) | Two cradles cut across a rising wave | Fit and access for the objects held |
| [Island](island.weave) | Concentrate height under one interface | Device sizes, sockets and cable exits |
| [Lantern](lantern.weave) | Shift a loft's waist and mouth off axis | Mounting and thermal requirements |
| [Pebble](pebble.weave) | A revolved spline and a narrow foot | Stability under load |
| [Pod](pod.weave) | Recess a thin band to separate two volumes | Split, hollow and fasten the housing |
| [Ribbon](ribbon.weave) | Fold one side profile around an open space | Actual device angle, screen and plug |
| [Spool](spool.weave) | Flare a turning surface away from the panel | Bore fit and torque transfer |
| [Sprout](sprout.weave) | Make the ears part of the silhouette | Drainage and saucer for a live plant |
| [Vent](vent.weave) | Group capsule slots in a broad margin | Airflow and panel attachment |
| [Vessel](vessel.weave) | Hollow a rounded rectangular loft | Capacity and watertightness |

## Worked examples with devices

[Kitten](kitten.weave) keeps the face below the screen. Its apron carries the eyes, whiskers and ears. A separate tapered support carries the phone. The plug runs through the seat to an open cable exit. The script checks visibility, stability, plug clearance, wall thickness, exit width and solid count for the modeled phone.

![Kitten phone stand](kitten.jpg)

[Terrace](terrace.weave) uses matched cradles with rounded cutaways. Cable channels open underneath, so the plugs can be laid in. Two device references exercise plug access, visibility and stability. This example and Kitten were developed from benchmark failures. Treat those prompts as practice cases when measuring generalization.

![Two-device dock](terrace.jpg)

To add a study, supply a parameter, a design explanation and a measurable check. Register its filename and search tags in [design.rs](../../crates/ploceus-cli/src/design.rs). Run `cargo test -p ploceus-cli design::tests`. Preview both ends of the parameter range before adopting it.

The studies illustrate shapes. They have no load, electrical, thermal or print certification.
