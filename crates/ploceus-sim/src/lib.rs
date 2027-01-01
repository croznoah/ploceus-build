//! Ploceus simulations. Every solver here takes plain geometry (triangle meshes, B-rep-derived
//! samples) plus loads and a material, runs inside a stated time budget, and returns numbers
//! with where they peak and the assumptions it made, ready for the digest. Language hookup
//! lives in ploceus-eval; this crate does not depend on the evaluator.
//!
//! Each module is owned by one workstream; keep cross-module edits small.

pub mod budget;     // time/step budgets shared by every solver
#[cfg(target_os = "linux")]
mod pages;          // large tables in large pages
pub mod pool;       // threads lent to the solvers
pub mod material;   // what parts are made of: the material type, the printed plastics, strength by direction
pub mod stock;      // metals, stock and moulded plastics, wood, composites, rubber
pub mod tetmesh;    // tetrahedral mesher from a closed triangle mesh
pub mod fea;        // linear static FEA, quadratic tets, sparse solver, adaptive refinement
pub(crate) mod near;  // what is near a place, of many spots that each reach some way
mod patches;        // what goes sideways through the flat spots a part is held or joined at
pub mod judge;      // what of a solve counts: found from the part's shape, never from the mesh
pub mod layer;      // one layer of elements through thin parts
pub mod sparse;     // sparse matrices, preconditioned CG, Lanczos/eigen
pub(crate) mod direct; // exact factors, for slender parts and equations solved many times
pub mod multigrid;  // the FEA solver's preconditioner and the solver around it
pub mod reduced;    // beams/plates/shells found from geometry: fast deflection/stress
pub mod modal;      // natural frequencies and how a part moves at each
pub mod nonlinear;  // large bending, rubbery materials
mod spine;          // how joined parts move about each other, to solve them in fewer steps
pub mod assembly;   // several parts pressed, glued and screwed together
pub mod lighten;    // where material carries nothing: topology optimisation
mod calculix;       // what was solved, written for CalculiX to solve as well
pub mod buckling;   // linear eigenvalue buckling
pub mod fatigue;    // cycles to failure from S-N tables
pub mod infill;     // solid walls round sparse infill, for the FEA
pub mod creep;      // creep under constant load over time
pub mod fasteners;  // pull-out, bearing, inserts, thread stripping, snap/hinge strain
pub mod regions;    // connected regions of a grid of cells, for the thermal and airflow solvers
pub(crate) mod planes; // a grid's planes, even or fitted to the sheets in it
pub mod glow;       // what surfaces radiate at each other
mod lean;           // slanted and round surfaces, each as a whole, for the air along them
pub mod still;      // how well still air cools a wall, a floor or a gap between fins
pub(crate) mod cells;  // heat between the cells of a grid
pub mod thermal;    // steady heat conduction
pub mod airflow;    // network model of openings, ducts and fans
pub mod airflow_cfd; // coarse potential-flow CFD of an enclosure's air, on request
pub mod water;      // drainage, pooling, flow paths
pub mod expansion;  // thermal expansion between parts
pub mod dynamics;   // rigid bodies with momentum, contact
pub mod kinematics; // mechanism kinematics, forces through mechanisms
pub mod solidmesh;  // closed triangle meshes of parts in place, for the thermal and water solvers
pub mod shaking;    // how far a part swings when it is shaken, and how hard that works it
pub mod softening;  // glass-transition and heat-deflection checks, environment presets
pub mod wear;       // Archard sliding wear: material wear rates, pins in holes
pub mod welds;      // welds: force along each bead, what fillets and butts take, how they tire
