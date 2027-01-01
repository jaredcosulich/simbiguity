---
section: added
---
- **Opt-in MacCormack advection and Taylor–Green viscous decay verification (`simbiguity-fluids`).** Added `Advection::{SemiLagrangian, MacCormack}` (defaulting to `SemiLagrangian`), `FluidParams::advection`, `advect_maccormack` / `advect_maccormack_into`, `advect_faces_maccormack` / `advect_faces_maccormack_into`, `Grid::sample_cell_bounds` / `sample_face_bounds`, and `Fluid::set_velocity_field`, with 2D periodic Taylor–Green vortex tests confirming physical viscous decay within 1% at `64²` under MacCormack advection.
