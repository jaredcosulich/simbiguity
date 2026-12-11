---
title: "Drop unneeded opt-level = 3 release overrides in Cargo.toml"
mode: backend
createdAt: "2026-12-11T17:30:00Z"
source: investigation
---

## Summary

From `docs/wasm-size-report.md` (commit `8e8cb475`, `rustc 1.99.0`), `Cargo.toml` overrides `[profile.release.package.<pkg>] opt-level = 3` for 7 crates. Measuring both WASM size and V8 execution speed showed that only `simbiguity-fluids` (+34% slower at `"z"`) and `simbiguity-terrain` (+44% slower at `"z"`) earn their size cost. For the other 5 crates, `opt-level = "z"` matched or beat `opt-level = 3` in V8 speed while cutting **-25,758 B** across scalar bridges (~51 KB counting SIMD pairs):
- `simbiguity_plants_wasm.wasm`: `399,258 B` -> `390,804 B` (**-8,454 B**, -2.1%; 130.63 ms vs 132.68 ms)
- `simbiguity_flocks_wasm.wasm`: `345,009 B` -> `337,528 B` (**-7,481 B**, -2.2%; 90.28 ms vs 110.18 ms)
- `simbiguity_turbid_wasm.wasm`: `91,482 B` -> `86,881 B` (**-4,601 B**, -5.0%)
- `simbiguity_life_wasm.wasm`: `107,236 B` -> `104,615 B` (**-2,621 B**, -2.4%; 1.60 ms vs 1.71 ms)
- `simbiguity_moisture_wasm.wasm`: `304,107 B` -> `301,506 B` (**-2,601 B**, -0.9%; 109.59 ms vs 136.80 ms)

## What to do

- Remove `[profile.release.package.<pkg>] opt-level = 3` in `Cargo.toml` for `simbiguity-plants`, `simbiguity-flocks`, `simbiguity-turbid`, `simbiguity-life`, and `simbiguity-moisture` (keep dev overrides and keep release overrides for `simbiguity-fluids` and `simbiguity-terrain`).
- Re-run `scripts/check-budgets.sh` and `xtask bench` to verify all native and WASM benchmarks stay within budget.
- Tighten those 10 scalar+SIMD limits in `site/pkg-budget.txt` downward.

## Acceptance Values

| Test | Expected | Tolerance | Level |
|---|---|---|---|
| `five_bridges_scalar_bytes_saved` | <= -25000 | — | required |
