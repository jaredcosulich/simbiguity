---
section: added
---
- **Legged locomotion engine (`simbiguity-locomotion`, `simbiguity-locomotion-wasm`, `site/demos/gaits/`).**
  - Added Layer-3 `#![no_std]` engine `simbiguity-locomotion` implementing inverted-pendulum walking (`v_max = sqrt(gL)`, duty factor > 0.5), conservative Spring-Loaded Inverted Pendulum (SLIP) running (duty factor < 0.5), Farley allometric leg stiffness (`k = 715 M^0.67`), an in-crate coupled-oscillator Central Pattern Generator (CPG) with Froude-number walk/run/trot/pace/canter/gallop transitions, and analytical two-link leg IK over arbitrary `ground_at(x, z)` terrain closures.
  - Added `human`, `dog`, `horse` and `cat` presets implementing `Simulation` and `Snapshot`, re-exported through `simbiguity::locomotion` (`locomotion` feature), plus the `simbiguity-locomotion-wasm` browser bridge and interactive `gaits` demo with Hildebrand footfall diagrams.
