---
section: changed
---
- **Speed checks that hold on any machine.** Five CPU microbenchmark guards (dune field, aquifer solve, spatial populations, pattern step, wood bake) move from raw wall-clock millisecond limits to same-run ratio budgets against a reference work loop, so they pass on slower hosts such as 2.2 GHz Broadwell CI runners; new 1440p budgets pin HDR frame encoding (≤ 4 ms) and the four-light soft-shadow pass (≤ 3 ms).
