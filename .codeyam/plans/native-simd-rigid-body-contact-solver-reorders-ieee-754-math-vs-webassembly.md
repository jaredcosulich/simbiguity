---
title: "Native SIMD rigid-body contact solver reorders IEEE-754 math vs WebAssembly"
mode: backend
createdAt: "2027-01-01T02:50:06Z"
source: proposed-plan
---

## Root cause
The native-only 2-wide isolated-box contact solver pre-multiplies inverse-mass basis vectors and inverse-determinant friction matrix entries, changing IEEE-754 rounding order relative to the scalar contact solver used on WebAssembly. On scenes with multiple tilted isolated rigid bodies, that native/WASM rounding difference can cause trajectories to diverge.

## Evidence
- `fnd-cfdc06b395a4` (wrong-result): native `#[cfg(not(target_arch = "wasm32"))]` fast paths reordered IEEE-754 operations relative to `wasm32`; scalar paths were aligned, while `impulse_fixed_x2` still reorders operations.
- `crates/simbiguity-physics/src/lib.rs:77` gates `mod impulse_fixed_x2` to `#[cfg(not(target_arch = "wasm32"))]`, and `crates/simbiguity-physics/src/impulse_fixed.rs:99` dispatches to it only off `wasm32`.
- `crates/simbiguity-physics/src/impulse_fixed_x2.rs:129` pre-multiplies `n_inv_m`, `t1_inv_m`, `t2_inv_m` and `crates/simbiguity-physics/src/impulse_fixed_x2.rs:155` pre-multiplies `f11`, `f12`, `f22` by `inv_det`.

## Smallest fix
Match the exact scalar IEEE-754 operation order in `crates/simbiguity-physics/src/impulse_fixed_x2.rs` to `crates/simbiguity-physics/src/impulse_fixed.rs` and add a bit-identity regression test covering tilted isolated 4-point box pairs.

## Cost of leaving it
Multi-box rigid-body scenes can silently diverge between native tests and browser WebAssembly runs, breaking cross-platform determinism guarantees.