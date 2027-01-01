---
section: added
---
- **Declared fixed world substeps (`simbiguity-physics`).** Added `Substeps`
  (`One`, `Two`, `Four`, `Eight`), `World::substeps` / `set_substeps` /
  `with_substeps`, and `RigidBody::with_ccd` so a physics world can declare 1,
  2, 4, or 8 deterministic substeps per frame without adaptive stepping.
