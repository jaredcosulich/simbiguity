#!/bin/sh
# Run every #[ignore = "reference_convergence"] test.
# The dev/test profile already compiles simbiguity-reference, simbiguity-render,
# and simbiguity-geometry at opt-level = 3 (whereas [profile.release] is tuned
# for WASM size with opt-level = "z", lto = true, and panic = "abort").
set -eu
exec cargo test -p xtask -- --ignored reference_has_converged references_converged "$@"
