# Round 6 Coverage Re-Measurement Report

Measured across the full Rust workspace using native LLVM source-based coverage (`rustc -C instrument-coverage` + `llvm-profdata` + `llvm-cov export --format=lcov`) with the `.codeyam/editor.json` `coverageExcludePaths` (`**/tests/**`, `**/examples/**`, `**/benches/**`) and unloosened `90.0%` global floor.

## Overall Before vs. After

| Stage | Hit Lines | Total Lines | Line Coverage | Delta vs. Floor (90.00%) |
|---|---:|---:|---:|---:|
| Before (Round 5, commit `44081cb`, squash-merged into `8ce14c69`) | — | — | 85.59% | -4.41 pp |
| Before (Round 6 reproduction test, `coverage-check`) | — | — | 86.4% | -3.60 pp |
| Before (PR #1 squash-merge `8ce14c69`, earliest git-preserved per-crate LCOV, 16 crates) | 13554 | 14935 | 90.75% | +0.75 pp |
| After (workspace source-only re-measurement, excluding `tests`/`examples`/`benches`) | 305167 | 323731 | 94.27% | +4.27 pp |
| After (`codeyam-editor editor coverage-check`, full LCOV tracefile) | 317635 | 337743 | 94.05% | +4.05 pp |

- Gain vs. Round 5 baseline (`85.59%`): **+8.68 pp** (source-only) / **+8.46 pp** (`coverage-check`)
- Gain vs. Round 6 reproduction baseline (`86.4%`): **+7.87 pp** (source-only) / **+7.65 pp** (`coverage-check`)
- Gain vs. PR #1 per-crate baseline `8ce14c69` (`13554/14935 = 90.75%` across 16 crates): **+3.51 pp** across **116** crates and **1529** instrumented source files (18564 uncovered source lines remaining).
- Scope reconciliation (`337743` vs. `323731` lines, delta **+14012** lines): both rows are computed from the same `target/llvm-cov/lcov.info` tracefile; the source-only row excludes `**/tests/**`, `**/examples/**`, and `**/benches/**` per `.codeyam/editor.json` `coverageExcludePaths`, while `codeyam-editor editor coverage-check` evaluates the full LCOV tracefile (`317635/337743 = 94.05%`, printed as `94.0%`). Both exceed the unloosened `90.0%` floor.

## Per-Crate Line Coverage

Per-crate `Before` figures come from the earliest git-preserved per-crate LCOV cache at PR #1 squash-merge `8ce14c69` (`2026-12-05`, 16 crates, `13554/14935 = 90.75%`); commits `44081cb` (`85.59%`) and the Round 6 reproduction (`86.4%`) were squash-merged into `8ce14c69` without separate per-crate artifacts. Crates added after `8ce14c69` are marked `— (new)`.

| Crate | Before (`8ce14c69`) | Before % | Files | Hit | Total | Uncovered | After % | Delta |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `repo-rules` | — (new) | — | 71 | 15529 | 16217 | 688 | 95.76% | — |
| `simbiguity` | 11/11 | 100.00% | 1 | 11 | 11 | 0 | 100.00% | +0.00 pp |
| `simbiguity-aeolian` | — (new) | — | 14 | 3461 | 3535 | 74 | 97.91% | — |
| `simbiguity-aeolian-wasm` | — (new) | — | 8 | 1148 | 1176 | 28 | 97.62% | — |
| `simbiguity-anim` | 565/565 | 100.00% | 6 | 565 | 565 | 0 | 100.00% | +0.00 pp |
| `simbiguity-audio` | — (new) | — | 9 | 1583 | 1597 | 14 | 99.12% | — |
| `simbiguity-audio-wasm` | — (new) | — | 8 | 1209 | 1253 | 44 | 96.49% | — |
| `simbiguity-aurora` | — (new) | — | 6 | 717 | 721 | 4 | 99.45% | — |
| `simbiguity-aurora-wasm` | — (new) | — | 15 | 1792 | 1848 | 56 | 96.97% | — |
| `simbiguity-avalanche` | — (new) | — | 10 | 2543 | 2611 | 68 | 97.40% | — |
| `simbiguity-avalanche-wasm` | — (new) | — | 12 | 1496 | 1528 | 32 | 97.91% | — |
| `simbiguity-bioelectric` | — (new) | — | 8 | 1090 | 1257 | 167 | 86.71% | — |
| `simbiguity-bioelectric-wasm` | — (new) | — | 3 | 89 | 432 | 343 | 20.60% | — |
| `simbiguity-chemistry` | — (new) | — | 9 | 1795 | 1799 | 4 | 99.78% | — |
| `simbiguity-chemistry-wasm` | — (new) | — | 13 | 1770 | 1819 | 49 | 97.31% | — |
| `simbiguity-ciphers` | — (new) | — | 5 | 639 | 667 | 28 | 95.80% | — |
| `simbiguity-ciphers-wasm` | — (new) | — | 2 | 42 | 174 | 132 | 24.14% | — |
| `simbiguity-circuits` | 2083/2261 | 92.13% | 14 | 3680 | 3880 | 200 | 94.85% | +2.72 pp |
| `simbiguity-circuits-puzzle` | 1052/1232 | 85.39% | 3 | 1319 | 1367 | 48 | 96.49% | +11.10 pp |
| `simbiguity-circuits-view` | 1315/1417 | 92.80% | 7 | 1779 | 1833 | 54 | 97.05% | +4.25 pp |
| `simbiguity-circuits-view-wasm` | — (new) | — | 14 | 1611 | 1828 | 217 | 88.13% | — |
| `simbiguity-circuits-wasm` | 658/746 | 88.20% | 8 | 1255 | 1402 | 147 | 89.51% | +1.31 pp |
| `simbiguity-colour` | — (new) | — | 13 | 1758 | 1799 | 41 | 97.72% | — |
| `simbiguity-colour-wasm` | — (new) | — | 4 | 587 | 629 | 42 | 93.32% | — |
| `simbiguity-core` | 415/417 | 99.52% | 12 | 1861 | 1923 | 62 | 96.78% | -2.74 pp |
| `simbiguity-epidemics` | — (new) | — | 12 | 1814 | 1847 | 33 | 98.21% | — |
| `simbiguity-epidemics-wasm` | — (new) | — | 6 | 637 | 690 | 53 | 92.32% | — |
| `simbiguity-evolution` | — (new) | — | 9 | 1221 | 1418 | 197 | 86.11% | — |
| `simbiguity-evolution-wasm` | — (new) | — | 12 | 1667 | 1797 | 130 | 92.77% | — |
| `simbiguity-films` | — (new) | — | 14 | 2221 | 2342 | 121 | 94.83% | — |
| `simbiguity-films-wasm` | — (new) | — | 10 | 1480 | 1521 | 41 | 97.30% | — |
| `simbiguity-fireflies-wasm` | — (new) | — | 14 | 2224 | 2317 | 93 | 95.99% | — |
| `simbiguity-flocks` | — (new) | — | 11 | 1710 | 1827 | 117 | 93.60% | — |
| `simbiguity-flocks-wasm` | — (new) | — | 8 | 1398 | 1475 | 77 | 94.78% | — |
| `simbiguity-fluids` | — (new) | — | 30 | 7257 | 7370 | 113 | 98.47% | — |
| `simbiguity-fluids-wasm` | — (new) | — | 6 | 1369 | 1445 | 76 | 94.74% | — |
| `simbiguity-geometry` | — (new) | — | 18 | 4297 | 4439 | 142 | 96.80% | — |
| `simbiguity-glaciers` | — (new) | — | 11 | 1750 | 1890 | 140 | 92.59% | — |
| `simbiguity-glaciers-wasm` | — (new) | — | 10 | 1021 | 1078 | 57 | 94.71% | — |
| `simbiguity-groundwater` | — (new) | — | 19 | 2319 | 2461 | 142 | 94.23% | — |
| `simbiguity-groundwater-wasm` | — (new) | — | 11 | 1814 | 1878 | 64 | 96.59% | — |
| `simbiguity-hemodynamics` | — (new) | — | 5 | 1151 | 1222 | 71 | 94.19% | — |
| `simbiguity-hemodynamics-wasm` | — (new) | — | 3 | 62 | 311 | 249 | 19.94% | — |
| `simbiguity-house-wasm` | — (new) | — | 7 | 1402 | 1632 | 230 | 85.91% | — |
| `simbiguity-hurricanes` | — (new) | — | 11 | 1778 | 1831 | 53 | 97.11% | — |
| `simbiguity-hurricanes-wasm` | — (new) | — | 8 | 1345 | 1390 | 45 | 96.76% | — |
| `simbiguity-ice` | — (new) | — | 14 | 1765 | 1887 | 122 | 93.53% | — |
| `simbiguity-ice-wasm` | — (new) | — | 12 | 1612 | 1642 | 30 | 98.17% | — |
| `simbiguity-lava` | — (new) | — | 11 | 1880 | 1898 | 18 | 99.05% | — |
| `simbiguity-lava-wasm` | — (new) | — | 9 | 1133 | 1162 | 29 | 97.50% | — |
| `simbiguity-learn` | — (new) | — | 19 | 2765 | 3037 | 272 | 91.04% | — |
| `simbiguity-learn-wasm` | — (new) | — | 6 | 506 | 600 | 94 | 84.33% | — |
| `simbiguity-life` | — (new) | — | 18 | 3192 | 3338 | 146 | 95.63% | — |
| `simbiguity-life-wasm` | — (new) | — | 14 | 2208 | 2322 | 114 | 95.09% | — |
| `simbiguity-lightning` | — (new) | — | 14 | 2905 | 3142 | 237 | 92.46% | — |
| `simbiguity-lightning-wasm` | — (new) | — | 12 | 2353 | 2508 | 155 | 93.82% | — |
| `simbiguity-locomotion` | — (new) | — | 15 | 2160 | 2373 | 213 | 91.02% | — |
| `simbiguity-locomotion-wasm` | — (new) | — | 12 | 2969 | 3155 | 186 | 94.10% | — |
| `simbiguity-materials` | — (new) | — | 8 | 1534 | 1572 | 38 | 97.58% | — |
| `simbiguity-math` | 1410/1417 | 99.51% | 24 | 6637 | 6770 | 133 | 98.04% | -1.47 pp |
| `simbiguity-moisture` | — (new) | — | 8 | 1140 | 1192 | 52 | 95.64% | — |
| `simbiguity-moisture-wasm` | — (new) | — | 6 | 1053 | 1118 | 65 | 94.19% | — |
| `simbiguity-morphogenesis` | — (new) | — | 11 | 2062 | 2177 | 115 | 94.72% | — |
| `simbiguity-morphogenesis-wasm` | — (new) | — | 2 | 333 | 412 | 79 | 80.83% | — |
| `simbiguity-neurons` | — (new) | — | 10 | 1914 | 2125 | 211 | 90.07% | — |
| `simbiguity-neurons-wasm` | — (new) | — | 4 | 567 | 669 | 102 | 84.75% | — |
| `simbiguity-optics` | — (new) | — | 9 | 2274 | 2378 | 104 | 95.63% | — |
| `simbiguity-optics-wasm` | — (new) | — | 7 | 1952 | 2037 | 85 | 95.83% | — |
| `simbiguity-orbits` | — (new) | — | 12 | 1432 | 1644 | 212 | 87.10% | — |
| `simbiguity-orbits-wasm` | — (new) | — | 10 | 1523 | 1691 | 168 | 90.07% | — |
| `simbiguity-perception` | — (new) | — | 7 | 1109 | 1131 | 22 | 98.05% | — |
| `simbiguity-perception-wasm` | — (new) | — | 4 | 567 | 644 | 77 | 88.04% | — |
| `simbiguity-physics` | 1304/1355 | 96.24% | 69 | 18404 | 19096 | 692 | 96.38% | +0.14 pp |
| `simbiguity-physics-view` | 207/211 | 98.10% | 21 | 5019 | 5216 | 197 | 96.22% | -1.88 pp |
| `simbiguity-physics-wasm` | 966/1044 | 92.53% | 10 | 2278 | 2435 | 157 | 93.55% | +1.02 pp |
| `simbiguity-plants` | — (new) | — | 30 | 6557 | 6934 | 377 | 94.56% | — |
| `simbiguity-plants-wasm` | — (new) | — | 26 | 5856 | 6140 | 284 | 95.37% | — |
| `simbiguity-plot` | 385/402 | 95.77% | 7 | 718 | 727 | 9 | 98.76% | +2.99 pp |
| `simbiguity-props` | — (new) | — | 13 | 3609 | 3651 | 42 | 98.85% | — |
| `simbiguity-puzzle` | 51/63 | 80.95% | 1 | 51 | 63 | 12 | 80.95% | +0.00 pp |
| `simbiguity-quakes` | — (new) | — | 10 | 1637 | 1867 | 230 | 87.68% | — |
| `simbiguity-quakes-wasm` | — (new) | — | 11 | 2384 | 2619 | 235 | 91.03% | — |
| `simbiguity-reference` | — (new) | — | 13 | 3701 | 3876 | 175 | 95.49% | — |
| `simbiguity-render` | 1370/1370 | 100.00% | 93 | 31733 | 33101 | 1368 | 95.87% | -4.13 pp |
| `simbiguity-render-wasm` | 733/1109 | 66.10% | 50 | 13215 | 14258 | 1043 | 92.68% | +26.59 pp |
| `simbiguity-rhythms` | — (new) | — | 8 | 2037 | 2071 | 34 | 98.36% | — |
| `simbiguity-rhythms-wasm` | — (new) | — | 4 | 932 | 977 | 45 | 95.39% | — |
| `simbiguity-rivers` | — (new) | — | 7 | 1927 | 2153 | 226 | 89.50% | — |
| `simbiguity-rivers-wasm` | — (new) | — | 7 | 1572 | 1637 | 65 | 96.03% | — |
| `simbiguity-signals` | — (new) | — | 9 | 1276 | 1310 | 34 | 97.40% | — |
| `simbiguity-signals-wasm` | — (new) | — | 4 | 397 | 514 | 117 | 77.24% | — |
| `simbiguity-sky` | — (new) | — | 9 | 2400 | 2457 | 57 | 97.68% | — |
| `simbiguity-sky-wasm` | — (new) | — | 2 | 374 | 434 | 60 | 86.18% | — |
| `simbiguity-snow` | — (new) | — | 15 | 1967 | 2035 | 68 | 96.66% | — |
| `simbiguity-snow-wasm` | — (new) | — | 13 | 1973 | 2038 | 65 | 96.81% | — |
| `simbiguity-stigmergy` | — (new) | — | 10 | 1469 | 1629 | 160 | 90.18% | — |
| `simbiguity-stigmergy-wasm` | — (new) | — | 3 | 521 | 549 | 28 | 94.90% | — |
| `simbiguity-surf` | — (new) | — | 13 | 2138 | 2217 | 79 | 96.44% | — |
| `simbiguity-surf-wasm` | — (new) | — | 11 | 1261 | 1285 | 24 | 98.13% | — |
| `simbiguity-terrain` | — (new) | — | 11 | 1801 | 1897 | 96 | 94.94% | — |
| `simbiguity-terrain-wasm` | — (new) | — | 6 | 807 | 856 | 49 | 94.28% | — |
| `simbiguity-texture` | — (new) | — | 17 | 3582 | 3671 | 89 | 97.58% | — |
| `simbiguity-thermal` | — (new) | — | 6 | 1234 | 1249 | 15 | 98.80% | — |
| `simbiguity-thermal-wasm` | — (new) | — | 6 | 696 | 720 | 24 | 96.67% | — |
| `simbiguity-turbid` | — (new) | — | 13 | 1640 | 1659 | 19 | 98.85% | — |
| `simbiguity-turbid-wasm` | — (new) | — | 4 | 485 | 530 | 45 | 91.51% | — |
| `simbiguity-walk-wasm` | — (new) | — | 9 | 1280 | 1350 | 70 | 94.81% | — |
| `simbiguity-waves` | — (new) | — | 17 | 3705 | 3855 | 150 | 96.11% | — |
| `simbiguity-waves-wasm` | — (new) | — | 11 | 1931 | 2029 | 98 | 95.17% | — |
| `simbiguity-weather` | — (new) | — | 11 | 1602 | 1759 | 157 | 91.07% | — |
| `simbiguity-weather-wasm` | — (new) | — | 4 | 929 | 1274 | 345 | 72.92% | — |
| `simbiguity-wildfire` | — (new) | — | 13 | 1937 | 2072 | 135 | 93.48% | — |
| `simbiguity-wildfire-wasm` | — (new) | — | 11 | 1187 | 1544 | 357 | 76.88% | — |
| `simbiguity-wind` | — (new) | — | 14 | 2504 | 2604 | 100 | 96.16% | — |
| `simbiguity-wind-wasm` | — (new) | — | 8 | 1110 | 1224 | 114 | 90.69% | — |
| `xtask` | 1029/1315 | 78.25% | 111 | 24520 | 27473 | 2953 | 89.25% | +11.00 pp |

## Round 6 Target Files

Note: `puzzle.rs` and `sandbox.rs` moved from `crates/simbiguity-render-wasm/src/` into `crates/simbiguity-circuits-view-wasm/src/` in commit `af7adc7e`.

| File | Hit | Total | Uncovered | Line % |
|---|---:|---:|---:|---:|
| `crates/simbiguity-circuits-view-wasm/src/puzzle.rs` | 310 | 435 | 125 | 71.26% |
| `crates/simbiguity-circuits-view/src/board_layout.rs` | 421 | 466 | 45 | 90.34% |
| `crates/simbiguity-circuits-view-wasm/src/sandbox.rs` | 164 | 179 | 15 | 91.62% |
| `crates/simbiguity-circuits/src/mna.rs` | 956 | 1103 | 147 | 86.67% |
| `crates/simbiguity-circuits-puzzle/src/share.rs` | 370 | 373 | 3 | 99.20% |
| `crates/simbiguity-render-wasm/src/lib.rs` | 27 | 48 | 21 | 56.25% |
| `crates/simbiguity-circuits-puzzle/src/lib.rs` | 653 | 697 | 44 | 93.69% |
| `crates/simbiguity-circuits-view/src/board.rs` | 442 | 442 | 0 | 100.00% |
| `crates/simbiguity-physics-wasm/src/lib.rs` | 1054 | 1128 | 74 | 93.44% |
| `crates/simbiguity-circuits-wasm/src/lib.rs` | 450 | 555 | 105 | 81.08% |
| `crates/simbiguity-physics/src/world.rs` | 818 | 855 | 37 | 95.67% |
| `crates/simbiguity-circuits-view/src/lib.rs` | 465 | 468 | 3 | 99.36% |

## Top 15 Remaining Uncovered Files

| File | Hit | Total | Uncovered | Line % |
|---|---:|---:|---:|---:|
| `xtask/src/webgpu_prototype.rs` | 185 | 520 | 335 | 35.58% |
| `crates/simbiguity-bioelectric-wasm/src/lib.rs` | 7 | 330 | 323 | 2.12% |
| `crates/simbiguity-weather-wasm/src/lib.rs` | 0 | 284 | 284 | 0.00% |
| `xtask/src/stencil_bench.rs` | 28 | 291 | 263 | 9.62% |
| `crates/simbiguity-hemodynamics-wasm/src/lib.rs` | 10 | 256 | 246 | 3.91% |
| `crates/simbiguity-render-wasm/src/indirect_sofa.rs` | 0 | 232 | 232 | 0.00% |
| `crates/simbiguity-rivers/src/field.rs` | 1502 | 1714 | 212 | 87.63% |
| `xtask/src/fit_material_format.rs` | 235 | 433 | 198 | 54.27% |
| `crates/simbiguity-wildfire-wasm/src/lib.rs` | 0 | 193 | 193 | 0.00% |
| `xtask/src/fit_material.rs` | 113 | 296 | 183 | 38.18% |
| `xtask/src/realism_breakdown.rs` | 296 | 466 | 170 | 63.52% |
| `xtask/src/bake.rs` | 57 | 225 | 168 | 25.33% |
| `crates/simbiguity-render-wasm/src/indirect.rs` | 223 | 386 | 163 | 57.77% |
| `crates/simbiguity-render/src/trace/gpu_pack.rs` | 356 | 517 | 161 | 68.86% |
| `crates/simbiguity-circuits/src/mna.rs` | 956 | 1103 | 147 | 86.67% |

## Verification

- `codeyam-editor editor coverage-check`: `coverage-check: PASS — 94.0% global across 1 runners (337743 lines)`
- Real WASM integration tests (`site/pkg/*.wasm`): 204 passed, 0 failed, 7 pre-existing skips across 211 tests in 69 suites (52 scalar+SIMD WASM bridges verified bit-for-bit against native Rust goldens via node --test "site/integration/*.test.js")

## Ledger and Acceptance Rules

- Active deliverables: `plan-1-632c-finish-re-measure` (`4. Re-measure`) and `finish-measure-from-round-6-close-the-coverage-gap-from-85-6-to-90-percent-with-behavioural-tests` (`1. Measure`, full per-file ledger recorded in `docs/coverage-per-file.md`).
- Unloosened global floor: `coverageThresholds.global.minLinePercent = 90` in `.codeyam/editor.json` (verified in `repo-rules::round6_coverage_proof::tests::round6_coverage_report_meets_global_floor_and_arithmetic_checks`).
- Strict verification: exact crate-to-overall and per-file integer sums, exact `8ce14c69` per-crate before-baseline sums (`13554/14935`), 0.01 pp rounding checks, exact `coverage-check` verdict reconciliation, zero loose tolerances (`< 10.0`, `|| true`), and real compiled `site/pkg/*.wasm` execution.
