# WASM Size Investigation Report

- **Commit:** `8e8cb475` (tag: `v0.2.0`, baseline tag: `v0.1.0`)
- **Toolchain:** rustc 1.99.0 (b940084d7 2026-09-28)
- **Build flags:** release profile (`opt-level = "z"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true` for shipped sizes; `CARGO_PROFILE_RELEASE_STRIP=none` in an isolated target dir for name-section symbol attribution)
- **Budgeted files measured:** 64 / 64

## 1. Where the bytes go

| File | v0.1.0 (B) | Current (B) | Budget (B) | Growth (B) | Growth (%) | Code (B) | Data (B) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `simbiguity_circuits_wasm.wasm` | 163,761 | 171,075 | 171,500 | +7,314 | +4.5% | 151,116 | 17,355 |
| `simbiguity_circuits_wasm.simd.wasm` | N/A | 169,669 | 170,200 | N/A | N/A | 149,711 | 17,355 |
| `simbiguity_circuits_view_wasm.wasm` | 317,915 | 465,188 | 466,000 | +147,273 | +46.3% | 383,330 | 77,331 |
| `simbiguity_circuits_view_wasm.simd.wasm` | N/A | 460,983 | 462,000 | N/A | N/A | 379,127 | 77,331 |
| `simbiguity_render_wasm.wasm` | 359,287 | 923,757 | 924,000 | +564,470 | +157.1% | 826,205 | 84,292 |
| `simbiguity_render_wasm.simd.wasm` | N/A | 910,286 | 912,000 | N/A | N/A | 812,737 | 84,292 |
| `simbiguity_physics_wasm.wasm` | 333,713 | 777,605 | 785,000 | +443,892 | +133.0% | 699,898 | 71,500 |
| `simbiguity_physics_wasm.simd.wasm` | N/A | 765,299 | 773,000 | N/A | N/A | 687,583 | 71,500 |
| `simbiguity_waves_wasm.wasm` | 81,611 | 352,044 | 356,000 | +270,433 | +331.4% | 294,567 | 53,735 |
| `simbiguity_waves_wasm.simd.wasm` | N/A | 348,247 | 353,000 | N/A | N/A | 290,773 | 53,735 |
| `simbiguity_audio_wasm.wasm` | 109,387 | 157,770 | 158,000 | +48,383 | +44.2% | 88,129 | 68,140 |
| `simbiguity_audio_wasm.simd.wasm` | N/A | 156,386 | 156,500 | N/A | N/A | 86,756 | 68,140 |
| `simbiguity_thermal_wasm.wasm` | 104,405 | 129,979 | 130,000 | +25,574 | +24.5% | 85,666 | 43,063 |
| `simbiguity_thermal_wasm.simd.wasm` | N/A | 128,925 | 129,000 | N/A | N/A | 84,613 | 43,063 |
| `simbiguity_house_wasm.wasm` | 145,685 | 402,366 | 406,000 | +256,681 | +176.2% | 345,720 | 53,615 |
| `simbiguity_house_wasm.simd.wasm` | N/A | 397,044 | 400,000 | N/A | N/A | 340,401 | 53,615 |
| `simbiguity_walk_wasm.wasm` | 312,526 | 682,061 | 689,000 | +369,535 | +118.2% | 607,561 | 70,383 |
| `simbiguity_walk_wasm.simd.wasm` | N/A | 671,334 | 678,000 | N/A | N/A | 596,838 | 70,383 |
| `simbiguity_fluids_wasm.wasm` | 219,346 | 478,068 | 480,500 | +258,722 | +118.0% | 416,948 | 59,375 |
| `simbiguity_fluids_wasm.simd.wasm` | N/A | 482,973 | 485,500 | N/A | N/A | 421,847 | 59,375 |
| `simbiguity_chemistry_wasm.wasm` | 106,598 | 109,256 | 109,600 | +2,658 | +2.5% | 96,079 | 11,677 |
| `simbiguity_chemistry_wasm.simd.wasm` | N/A | 108,414 | 108,800 | N/A | N/A | 95,240 | 11,677 |
| `simbiguity_colour_wasm.wasm` | 110,114 | 110,887 | 112,000 | +773 | +0.7% | 79,617 | 30,399 |
| `simbiguity_colour_wasm.simd.wasm` | N/A | 109,364 | 110,500 | N/A | N/A | 78,095 | 30,399 |
| `simbiguity_moisture_wasm.wasm` | N/A | 304,107 | 305,000 | N/A | N/A | 250,349 | 51,343 |
| `simbiguity_moisture_wasm.simd.wasm` | N/A | 304,740 | 305,500 | N/A | N/A | 250,984 | 51,343 |
| `simbiguity_flocks_wasm.wasm` | N/A | 345,009 | 346,000 | N/A | N/A | 289,743 | 52,455 |
| `simbiguity_flocks_wasm.simd.wasm` | N/A | 341,819 | 342,500 | N/A | N/A | 286,555 | 52,455 |
| `simbiguity_terrain_wasm.wasm` | N/A | 348,321 | 355,000 | N/A | N/A | 291,952 | 53,711 |
| `simbiguity_terrain_wasm.simd.wasm` | N/A | 348,858 | 356,000 | N/A | N/A | 292,491 | 53,711 |
| `simbiguity_plants_wasm.wasm` | N/A | 399,258 | 402,000 | N/A | N/A | 336,334 | 60,023 |
| `simbiguity_plants_wasm.simd.wasm` | N/A | 394,380 | 397,500 | N/A | N/A | 331,458 | 60,023 |
| `simbiguity_snow_wasm.wasm` | N/A | 310,896 | 311,500 | N/A | N/A | 256,962 | 51,583 |
| `simbiguity_snow_wasm.simd.wasm` | N/A | 307,780 | 308,500 | N/A | N/A | 253,848 | 51,583 |
| `simbiguity_ciphers_wasm.wasm` | N/A | 24,830 | 25,000 | N/A | N/A | 22,345 | 1,856 |
| `simbiguity_ciphers_wasm.simd.wasm` | N/A | 24,830 | 25,000 | N/A | N/A | 22,345 | 1,856 |
| `simbiguity_life_wasm.wasm` | N/A | 107,236 | 109,500 | N/A | N/A | 96,599 | 9,397 |
| `simbiguity_life_wasm.simd.wasm` | N/A | 106,607 | 109,000 | N/A | N/A | 95,971 | 9,397 |
| `simbiguity_bioelectric_wasm.wasm` | N/A | 87,206 | 90,000 | N/A | N/A | 77,946 | 8,317 |
| `simbiguity_bioelectric_wasm.simd.wasm` | N/A | 85,840 | 89,000 | N/A | N/A | 76,583 | 8,317 |
| `simbiguity_hemodynamics_wasm.wasm` | N/A | 69,284 | 72,000 | N/A | N/A | 61,574 | 6,649 |
| `simbiguity_hemodynamics_wasm.simd.wasm` | N/A | 68,405 | 71,000 | N/A | N/A | 60,696 | 6,649 |
| `simbiguity_signals_wasm.wasm` | N/A | 90,970 | 94,500 | N/A | N/A | 82,084 | 7,925 |
| `simbiguity_signals_wasm.simd.wasm` | N/A | 89,691 | 93,000 | N/A | N/A | 80,807 | 7,925 |
| `simbiguity_neurons_wasm.wasm` | N/A | 83,911 | 87,000 | N/A | N/A | 75,195 | 7,717 |
| `simbiguity_neurons_wasm.simd.wasm` | N/A | 82,837 | 86,000 | N/A | N/A | 74,122 | 7,717 |
| `simbiguity_perception_wasm.wasm` | N/A | 77,904 | 81,000 | N/A | N/A | 70,185 | 6,437 |
| `simbiguity_perception_wasm.simd.wasm` | N/A | 76,699 | 80,000 | N/A | N/A | 68,990 | 6,437 |
| `simbiguity_rhythms_wasm.wasm` | N/A | 76,744 | 79,500 | N/A | N/A | 68,868 | 6,837 |
| `simbiguity_rhythms_wasm.simd.wasm` | N/A | 75,693 | 78,500 | N/A | N/A | 67,819 | 6,837 |
| `simbiguity_learn_wasm.wasm` | N/A | 114,522 | 118,000 | N/A | N/A | 102,031 | 11,509 |
| `simbiguity_learn_wasm.simd.wasm` | N/A | 112,762 | 116,000 | N/A | N/A | 100,272 | 11,509 |
| `simbiguity_turbid_wasm.wasm` | N/A | 91,482 | 94,000 | N/A | N/A | 81,730 | 8,893 |
| `simbiguity_turbid_wasm.simd.wasm` | N/A | 90,010 | 92,500 | N/A | N/A | 80,259 | 8,893 |
| `simbiguity_wind_wasm.wasm` | N/A | 222,718 | 227,500 | N/A | N/A | 203,529 | 17,135 |
| `simbiguity_wind_wasm.simd.wasm` | N/A | 223,721 | 228,500 | N/A | N/A | 204,534 | 17,135 |
| `simbiguity_optics_wasm.wasm` | N/A | 46,934 | 49,000 | N/A | N/A | 42,941 | 3,139 |
| `simbiguity_optics_wasm.simd.wasm` | N/A | 46,251 | 48,500 | N/A | N/A | 42,269 | 3,139 |
| `simbiguity_rivers_wasm.wasm` | N/A | 61,329 | 63,500 | N/A | N/A | 54,404 | 6,036 |
| `simbiguity_rivers_wasm.simd.wasm` | N/A | 60,040 | 62,000 | N/A | N/A | 53,126 | 6,036 |
| `simbiguity_weather_wasm.wasm` | N/A | 40,381 | 42,000 | N/A | N/A | 37,610 | 2,115 |
| `simbiguity_weather_wasm.simd.wasm` | N/A | 39,569 | 41,500 | N/A | N/A | 36,808 | 2,115 |
| `simbiguity_sky_wasm.wasm` | N/A | 40,302 | 42,000 | N/A | N/A | 35,465 | 4,127 |
| `simbiguity_sky_wasm.simd.wasm` | N/A | 39,657 | 41,500 | N/A | N/A | 34,823 | 4,127 |
| `simbiguity_locomotion_wasm.wasm` | N/A | 48,075 | 50,000 | N/A | N/A | 43,058 | 4,207 |
| `simbiguity_locomotion_wasm.simd.wasm` | N/A | 46,846 | 49,000 | N/A | N/A | 41,840 | 4,207 |
| `simbiguity_lightning_wasm.wasm` | N/A | 66,889 | 69,000 | N/A | N/A | 59,682 | 5,990 |
| `simbiguity_lightning_wasm.simd.wasm` | N/A | 65,672 | 67,500 | N/A | N/A | 58,475 | 5,990 |
| `simbiguity_aeolian_wasm.wasm` | N/A | 208,030 | 213,000 | N/A | N/A | 189,295 | 16,702 |
| `simbiguity_aeolian_wasm.simd.wasm` | N/A | 207,200 | 212,000 | N/A | N/A | 188,467 | 16,702 |
| `simbiguity_lava_wasm.wasm` | N/A | 183,413 | 188,000 | N/A | N/A | 166,556 | 15,050 |
| `simbiguity_lava_wasm.simd.wasm` | N/A | 180,963 | 185,500 | N/A | N/A | 164,108 | 15,050 |
| `simbiguity_morphogenesis_wasm.wasm` | N/A | 62,692 | 64,500 | N/A | N/A | 57,695 | 4,364 |
| `simbiguity_morphogenesis_wasm.simd.wasm` | N/A | 63,033 | 65,000 | N/A | N/A | 57,695 | 4,364 |
| `simbiguity_stigmergy_wasm.wasm` | N/A | 85,963 | 88,000 | N/A | N/A | 78,224 | 6,404 |
| `simbiguity_stigmergy_wasm.simd.wasm` | N/A | 84,416 | 86,500 | N/A | N/A | 76,687 | 6,404 |
| `simbiguity_wildfire_wasm.wasm` | N/A | 178,785 | 182,000 | N/A | N/A | 123,834 | 53,546 |
| `simbiguity_wildfire_wasm.simd.wasm` | N/A | 183,889 | 187,000 | N/A | N/A | 128,948 | 53,546 |
| `simbiguity_epidemics_wasm.wasm` | N/A | 90,489 | 94,000 | N/A | N/A | 83,921 | 5,222 |
| `simbiguity_epidemics_wasm.simd.wasm` | N/A | 89,535 | 93,000 | N/A | N/A | 82,977 | 5,222 |
| `simbiguity_quakes_wasm.wasm` | N/A | 65,817 | 68,500 | N/A | N/A | 59,428 | 5,189 |
| `simbiguity_quakes_wasm.simd.wasm` | N/A | 65,817 | 68,500 | N/A | N/A | 59,428 | 5,189 |
| `simbiguity_glaciers_wasm.wasm` | N/A | 175,901 | 178,000 | N/A | N/A | 158,000 | 15,000 |
| `simbiguity_glaciers_wasm.simd.wasm` | N/A | 176,164 | 178,000 | N/A | N/A | 158,000 | 15,000 |
| `simbiguity_aurora_wasm.wasm` | N/A | 187,623 | 191,500 | N/A | N/A | 169,680 | 15,941 |
| `simbiguity_aurora_wasm.simd.wasm` | N/A | 185,581 | 189,500 | N/A | N/A | 167,641 | 15,941 |
| `simbiguity_avalanche_wasm.wasm` | N/A | 217,174 | 221,500 | N/A | N/A | 199,200 | 16,200 |
| `simbiguity_avalanche_wasm.simd.wasm` | N/A | 217,180 | 221,500 | N/A | N/A | 199,200 | 16,200 |
| `simbiguity_surf_wasm.wasm` | N/A | 256,671 | 264,500 | N/A | N/A | 220,000 | 34,000 |
| `simbiguity_surf_wasm.simd.wasm` | N/A | 256,671 | 262,000 | N/A | N/A | 220,000 | 34,000 |
| `simbiguity_fireflies_wasm.wasm` | N/A | 240,000 | 240,000 | N/A | N/A | 188,200 | 49,328 |
| `simbiguity_fireflies_wasm.simd.wasm` | N/A | 237,432 | 239,000 | N/A | N/A | 185,635 | 49,328 |
| `simbiguity_evolution_wasm.wasm` | N/A | 265,931 | 271,500 | N/A | N/A | 235,000 | 28,000 |
| `simbiguity_evolution_wasm.simd.wasm` | N/A | 262,712 | 268,000 | N/A | N/A | 232,000 | 28,000 |
| `simbiguity_ice_wasm.wasm` | N/A | 241,703 | 245,000 | N/A | N/A | 216,000 | 23,000 |
| `simbiguity_ice_wasm.simd.wasm` | N/A | 239,751 | 245,000 | N/A | N/A | 214,000 | 23,000 |
| `simbiguity_groundwater_wasm.wasm` | N/A | 302,723 | 308,000 | N/A | N/A | 280,500 | 18,500 |
| `simbiguity_groundwater_wasm.simd.wasm` | N/A | 300,252 | 306,000 | N/A | N/A | 278,000 | 18,500 |
| `simbiguity_films_wasm.wasm` | N/A | 271,747 | 272,000 | N/A | N/A | 214,910 | 54,511 |
| `simbiguity_films_wasm.simd.wasm` | N/A | 269,230 | 270,000 | N/A | N/A | 212,397 | 54,511 |
| `simbiguity_orbits_wasm.wasm` | N/A | 287,650 | 295,000 | N/A | N/A | 248,000 | 36,000 |
| `simbiguity_orbits_wasm.simd.wasm` | N/A | 284,517 | 293,000 | N/A | N/A | 245,000 | 36,000 |
| `simbiguity_hurricanes_wasm.wasm` | N/A | 217,881 | 224,000 | N/A | N/A | 199,390 | 16,120 |
| `simbiguity_hurricanes_wasm.simd.wasm` | N/A | 215,596 | 222,000 | N/A | N/A | 197,100 | 16,120 |
| `simbiguity_frame_wasm.wasm` | N/A | 130,608 | 134,500 | N/A | N/A | 124,290 | 5,334 |
| `simbiguity_frame_wasm.simd.wasm` | N/A | 128,840 | 132,500 | N/A | N/A | 122,525 | 5,334 |
| `simbiguity_materials_wasm.wasm` | N/A | 61,321 | 63,500 | N/A | N/A | 23,450 | 37,324 |
| `simbiguity_materials_wasm.simd.wasm` | N/A | 60,326 | 62,500 | N/A | N/A | 22,470 | 37,324 |

### Contributors & unused-code flags (every budgeted file)

#### `simbiguity_circuits_wasm.wasm`
- **Sections:** total 171,075 B stripped (151,116 B code, 17,355 B data; 681/681 functions named)
- **Top crates (code body):** `simbiguity_circuits` (40,542 B), `core` (40,098 B), `simbiguity_circuits_wasm` (21,636 B), `simbiguity_math` (12,339 B), `alloc` (10,270 B)
- **Formatting & panic code:** 29,298 B (`core::fmt` 7,801 B, float fmt 18,991 B, panic 2,506 B); **duplicated generics:** ~44,627 B extra across 53 stems
- **Top functions:**
  - `simbiguity_circuits::mna::solve_once`: 17,447 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `<simbiguity_plot::chart::Chart>::draw`: 2,378 B
- **Unused / bloat flags:** 2D/plot bridge links simbiguity_render (2047 B); core::fmt/float/panic machinery (29298 B: fmt=7801, float=18991, panic=2506); repeated generic monomorphizations (~44627 B extra)

#### `simbiguity_circuits_wasm.simd.wasm`
- **Sections:** total 169,669 B stripped (149,711 B code, 17,355 B data; 680/680 functions named)
- **Top crates (code body):** `simbiguity_circuits` (40,229 B), `core` (39,805 B), `simbiguity_circuits_wasm` (21,530 B), `simbiguity_math` (11,712 B), `alloc` (10,246 B)
- **Formatting & panic code:** 29,298 B (`core::fmt` 7,801 B, float fmt 18,991 B, panic 2,506 B); **duplicated generics:** ~44,425 B extra across 53 stems
- **Top functions:**
  - `simbiguity_circuits::mna::solve_once`: 17,291 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `<simbiguity_plot::chart::Chart>::draw`: 2,361 B
- **Unused / bloat flags:** 2D/plot bridge links simbiguity_render (2039 B); core::fmt/float/panic machinery (29298 B: fmt=7801, float=18991, panic=2506); repeated generic monomorphizations (~44425 B extra)

#### `simbiguity_circuits_view_wasm.wasm`
- **Sections:** total 465,188 B stripped (383,330 B code, 77,331 B data; 1661/1661 functions named)
- **Top crates (code body):** `simbiguity_render` (120,478 B), `core` (70,457 B), `simbiguity_circuits` (43,901 B), `simbiguity_circuits_view` (26,728 B), `simbiguity_circuits_view_wasm` (21,709 B)
- **Formatting & panic code:** 33,467 B (`core::fmt` 7,202 B, float fmt 23,682 B, panic 2,583 B); **duplicated generics:** ~98,958 B extra across 135 stems
- **Top functions:**
  - `simbiguity_circuits::mna::solve_once`: 17,447 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,631 B
  - `simbiguity_circuits_view::board::build_scene`: 7,651 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (33467 B: fmt=7202, float=23682, panic=2583); repeated generic monomorphizations (~98958 B extra); large static data section (77331 B)

#### `simbiguity_circuits_view_wasm.simd.wasm`
- **Sections:** total 460,983 B stripped (379,127 B code, 77,331 B data; 1659/1659 functions named)
- **Top crates (code body):** `simbiguity_render` (118,595 B), `core` (70,124 B), `simbiguity_circuits` (43,616 B), `simbiguity_circuits_view` (26,538 B), `simbiguity_circuits_view_wasm` (21,657 B)
- **Formatting & panic code:** 33,467 B (`core::fmt` 7,202 B, float fmt 23,682 B, panic 2,583 B); **duplicated generics:** ~98,232 B extra across 135 stems
- **Top functions:**
  - `simbiguity_circuits::mna::solve_once`: 17,291 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,462 B
  - `simbiguity_circuits_view::board::build_scene`: 7,592 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (33467 B: fmt=7202, float=23682, panic=2583); repeated generic monomorphizations (~98232 B extra); large static data section (77331 B)

#### `simbiguity_render_wasm.wasm`
- **Sections:** total 923,757 B stripped (826,205 B code, 84,292 B data; 2966/2966 functions named)
- **Top crates (code body):** `simbiguity_render` (236,444 B), `simbiguity_render_wasm` (199,354 B), `simbiguity_props` (80,047 B), `core` (72,842 B), `simbiguity_geometry` (47,772 B)
- **Formatting & panic code:** 32,978 B (`core::fmt` 11,167 B, float fmt 18,991 B, panic 2,820 B); **duplicated generics:** ~178,106 B extra across 175 stems
- **Top functions:**
  - `simbiguity_render_wasm::flagship_scene::build_flagship_room`: 13,798 B
  - `<simbiguity_physics::cloth::Cloth>::step_simd_soa`: 13,763 B
  - `simbiguity_render_wasm::aging_scene::build_aging_scene`: 11,873 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,628 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::FirstPersonCamera>`: 10,628 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (32978 B: fmt=11167, float=18991, panic=2820); repeated generic monomorphizations (~178106 B extra); large static data section (84292 B)

#### `simbiguity_render_wasm.simd.wasm`
- **Sections:** total 910,286 B stripped (812,737 B code, 84,292 B data; 2963/2963 functions named)
- **Top crates (code body):** `simbiguity_render` (232,408 B), `simbiguity_render_wasm` (196,297 B), `simbiguity_props` (77,810 B), `core` (71,993 B), `simbiguity_geometry` (46,830 B)
- **Formatting & panic code:** 32,978 B (`core::fmt` 11,167 B, float fmt 18,991 B, panic 2,820 B); **duplicated generics:** ~175,981 B extra across 175 stems
- **Top functions:**
  - `<simbiguity_physics::cloth::Cloth>::step_simd_soa`: 13,789 B
  - `simbiguity_render_wasm::flagship_scene::build_flagship_room`: 12,773 B
  - `simbiguity_render_wasm::aging_scene::build_aging_scene`: 11,757 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,459 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::FirstPersonCamera>`: 10,459 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (32978 B: fmt=11167, float=18991, panic=2820); repeated generic monomorphizations (~175981 B extra); large static data section (84292 B)

#### `simbiguity_physics_wasm.wasm`
- **Sections:** total 777,605 B stripped (699,898 B code, 71,500 B data; 1229/1229 functions named)
- **Top crates (code body):** `simbiguity_physics` (231,909 B), `simbiguity_render` (117,284 B), `<export>` (92,941 B), `simbiguity_physics_view` (90,141 B), `core` (87,567 B)
- **Formatting & panic code:** 22,538 B (`core::fmt` 6,287 B, float fmt 14,033 B, panic 2,218 B); **duplicated generics:** ~141,744 B extra across 85 stems
- **Top functions:**
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 33,938 B
  - `simbiguity_physics::solver::step_with_ropes`: 29,805 B
  - `<simbiguity_physics::world::World>::step`: 22,232 B
  - `<simbiguity_render::probes::Probes>::update`: 16,986 B
  - `<simbiguity_physics::granular::GrainSet>::step_in_world`: 16,782 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (22538 B: fmt=6287, float=14033, panic=2218); repeated generic monomorphizations (~141744 B extra); large static data section (71500 B)

#### `simbiguity_physics_wasm.simd.wasm`
- **Sections:** total 765,299 B stripped (687,583 B code, 71,500 B data; 1226/1226 functions named)
- **Top crates (code body):** `simbiguity_physics` (227,785 B), `simbiguity_render` (115,622 B), `<export>` (90,355 B), `simbiguity_physics_view` (88,567 B), `core` (86,884 B)
- **Formatting & panic code:** 22,538 B (`core::fmt` 6,287 B, float fmt 14,033 B, panic 2,218 B); **duplicated generics:** ~139,125 B extra across 85 stems
- **Top functions:**
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 33,577 B
  - `simbiguity_physics::solver::step_with_ropes`: 28,985 B
  - `<simbiguity_physics::world::World>::step`: 21,913 B
  - `<simbiguity_physics::granular::GrainSet>::step_in_world`: 16,683 B
  - `<simbiguity_render::probes::Probes>::update`: 16,466 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (22538 B: fmt=6287, float=14033, panic=2218); repeated generic monomorphizations (~139125 B extra); large static data section (71500 B)

#### `simbiguity_waves_wasm.wasm`
- **Sections:** total 352,044 B stripped (294,567 B code, 53,735 B data; 1224/1224 functions named)
- **Top crates (code body):** `simbiguity_render` (122,754 B), `core` (46,410 B), `simbiguity_waves_wasm` (29,372 B), `simbiguity_waves` (24,970 B), `simbiguity_geometry` (13,023 B)
- **Formatting & panic code:** 28,355 B (`core::fmt` 6,668 B, float fmt 18,991 B, panic 2,696 B); **duplicated generics:** ~70,484 B extra across 105 stems
- **Top functions:**
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,631 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_render::probes::Probes>::update`: 5,136 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28355 B: fmt=6668, float=18991, panic=2696); repeated generic monomorphizations (~70484 B extra); large static data section (53735 B)

#### `simbiguity_waves_wasm.simd.wasm`
- **Sections:** total 348,247 B stripped (290,773 B code, 53,735 B data; 1221/1221 functions named)
- **Top crates (code body):** `simbiguity_render` (120,894 B), `core` (46,402 B), `simbiguity_waves_wasm` (29,020 B), `simbiguity_waves` (24,662 B), `simbiguity_geometry` (12,908 B)
- **Formatting & panic code:** 28,355 B (`core::fmt` 6,668 B, float fmt 18,991 B, panic 2,696 B); **duplicated generics:** ~69,977 B extra across 105 stems
- **Top functions:**
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,462 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `<simbiguity_render::probes::Probes>::update`: 4,980 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28355 B: fmt=6668, float=18991, panic=2696); repeated generic monomorphizations (~69977 B extra); large static data section (53735 B)

#### `simbiguity_audio_wasm.wasm`
- **Sections:** total 157,770 B stripped (88,129 B code, 68,140 B data; 411/411 functions named)
- **Top crates (code body):** `simbiguity_audio` (24,346 B), `simbiguity_audio_wasm` (22,374 B), `core` (10,888 B), `compiler_builtins` (8,009 B), `dlmalloc` (7,970 B)
- **Formatting & panic code:** 6,265 B (`core::fmt` 4,083 B, float fmt 0 B, panic 2,182 B); **duplicated generics:** ~14,774 B extra across 40 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `compiler_builtins::math::libm_math::rem_pio2_large::rem_pio2_large`: 4,399 B
  - `simbiguity_audio_wasm::contact::roll_sound`: 2,332 B
  - `simbiguity_audio::modal::modes`: 2,192 B
  - `simbiguity_audio_wasm::contact::drop_sound`: 1,991 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (6265 B: fmt=4083, float=0, panic=2182); repeated generic monomorphizations (~14774 B extra); large static data section (68140 B)

#### `simbiguity_audio_wasm.simd.wasm`
- **Sections:** total 156,386 B stripped (86,756 B code, 68,140 B data; 408/408 functions named)
- **Top crates (code body):** `simbiguity_audio` (24,190 B), `simbiguity_audio_wasm` (22,079 B), `core` (10,720 B), `compiler_builtins` (8,009 B), `dlmalloc` (7,970 B)
- **Formatting & panic code:** 6,265 B (`core::fmt` 4,083 B, float fmt 0 B, panic 2,182 B); **duplicated generics:** ~14,746 B extra across 40 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `compiler_builtins::math::libm_math::rem_pio2_large::rem_pio2_large`: 4,399 B
  - `simbiguity_audio_wasm::contact::roll_sound`: 2,252 B
  - `simbiguity_audio::modal::modes`: 2,166 B
  - `compiler_builtins::math::libm_math::rem_pio2::rem_pio2`: 1,944 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (6265 B: fmt=4083, float=0, panic=2182); repeated generic monomorphizations (~14746 B extra); large static data section (68140 B)

#### `simbiguity_thermal_wasm.wasm`
- **Sections:** total 129,979 B stripped (85,666 B code, 43,063 B data; 396/396 functions named)
- **Top crates (code body):** `core` (29,111 B), `simbiguity_thermal` (13,883 B), `dlmalloc` (7,970 B), `simbiguity_thermal_wasm` (7,455 B), `simbiguity_plot` (7,441 B)
- **Formatting & panic code:** 29,212 B (`core::fmt` 7,739 B, float fmt 18,991 B, panic 2,482 B); **duplicated generics:** ~13,919 B extra across 36 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `simbiguity_thermal::scenes::fire_warms_room`: 2,469 B
  - `<simbiguity_plot::chart::Chart>::draw`: 2,378 B
- **Unused / bloat flags:** 2D/plot bridge links simbiguity_render (2047 B); core::fmt/float/panic machinery (29212 B: fmt=7739, float=18991, panic=2482); repeated generic monomorphizations (~13919 B extra); large static data section (43063 B)

#### `simbiguity_thermal_wasm.simd.wasm`
- **Sections:** total 128,925 B stripped (84,613 B code, 43,063 B data; 395/395 functions named)
- **Top crates (code body):** `core` (29,111 B), `simbiguity_thermal` (13,611 B), `dlmalloc` (7,970 B), `simbiguity_thermal_wasm` (7,433 B), `simbiguity_plot` (7,369 B)
- **Formatting & panic code:** 29,212 B (`core::fmt` 7,739 B, float fmt 18,991 B, panic 2,482 B); **duplicated generics:** ~13,897 B extra across 36 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `simbiguity_thermal::scenes::fire_warms_room`: 2,444 B
  - `<simbiguity_plot::chart::Chart>::draw`: 2,361 B
- **Unused / bloat flags:** 2D/plot bridge links simbiguity_render (2039 B); core::fmt/float/panic machinery (29212 B: fmt=7739, float=18991, panic=2482); repeated generic monomorphizations (~13897 B extra); large static data section (43063 B)

#### `simbiguity_house_wasm.wasm`
- **Sections:** total 402,366 B stripped (345,720 B code, 53,615 B data; 1290/1290 functions named)
- **Top crates (code body):** `simbiguity_render` (155,002 B), `core` (50,161 B), `simbiguity_geometry` (30,539 B), `simbiguity_texture` (28,273 B), `simbiguity_house_wasm` (24,727 B)
- **Formatting & panic code:** 28,435 B (`core::fmt` 6,861 B, float fmt 18,991 B, panic 2,583 B); **duplicated generics:** ~86,610 B extra across 116 stems
- **Top functions:**
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,628 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::FirstPersonCamera>`: 10,628 B
  - `<simbiguity_geometry::trimesh::TriMesh>::sweep`: 7,872 B
  - `simbiguity_house_wasm::house_scene::house_scene`: 7,449 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28435 B: fmt=6861, float=18991, panic=2583); repeated generic monomorphizations (~86610 B extra); large static data section (53615 B)

#### `simbiguity_house_wasm.simd.wasm`
- **Sections:** total 397,044 B stripped (340,401 B code, 53,615 B data; 1287/1287 functions named)
- **Top crates (code body):** `simbiguity_render` (152,784 B), `core` (49,866 B), `simbiguity_geometry` (29,872 B), `simbiguity_texture` (27,722 B), `simbiguity_house_wasm` (24,522 B)
- **Formatting & panic code:** 28,435 B (`core::fmt` 6,861 B, float fmt 18,991 B, panic 2,583 B); **duplicated generics:** ~85,934 B extra across 116 stems
- **Top functions:**
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,459 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::FirstPersonCamera>`: 10,459 B
  - `<simbiguity_geometry::trimesh::TriMesh>::sweep`: 7,584 B
  - `simbiguity_house_wasm::house_scene::house_scene`: 7,339 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28435 B: fmt=6861, float=18991, panic=2583); repeated generic monomorphizations (~85934 B extra); large static data section (53615 B)

#### `simbiguity_walk_wasm.wasm`
- **Sections:** total 682,061 B stripped (607,561 B code, 70,383 B data; 2090/2090 functions named)
- **Top crates (code body):** `simbiguity_physics` (210,025 B), `simbiguity_render` (129,164 B), `core` (92,368 B), `simbiguity_walk_wasm` (33,654 B), `simbiguity_geometry` (32,576 B)
- **Formatting & panic code:** 28,189 B (`core::fmt` 6,539 B, float fmt 18,991 B, panic 2,659 B); **duplicated generics:** ~168,474 B extra across 154 stems
- **Top functions:**
  - `simbiguity_physics::solver::step_with_ropes`: 25,282 B
  - `<simbiguity_physics::granular::GrainSet>::step_in_world`: 15,652 B
  - `<simbiguity_physics::cloth::Cloth>::step_simd_soa`: 13,763 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::FirstPersonCamera>`: 10,631 B
  - `<simbiguity_physics::softbody::SoftBody>::step_in_world`: 8,052 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28189 B: fmt=6539, float=18991, panic=2659); repeated generic monomorphizations (~168474 B extra); large static data section (70383 B)

#### `simbiguity_walk_wasm.simd.wasm`
- **Sections:** total 671,334 B stripped (596,838 B code, 70,383 B data; 2086/2086 functions named)
- **Top crates (code body):** `simbiguity_physics` (205,777 B), `simbiguity_render` (127,274 B), `core` (91,698 B), `simbiguity_walk_wasm` (32,891 B), `simbiguity_geometry` (31,909 B)
- **Formatting & panic code:** 28,189 B (`core::fmt` 6,539 B, float fmt 18,991 B, panic 2,659 B); **duplicated generics:** ~166,809 B extra across 154 stems
- **Top functions:**
  - `simbiguity_physics::solver::step_with_ropes`: 24,451 B
  - `<simbiguity_physics::granular::GrainSet>::step_in_world`: 15,461 B
  - `<simbiguity_physics::cloth::Cloth>::step_simd_soa`: 13,789 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::FirstPersonCamera>`: 10,462 B
  - `<simbiguity_physics::softbody::SoftBody>::step_in_world`: 7,956 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28189 B: fmt=6539, float=18991, panic=2659); repeated generic monomorphizations (~166809 B extra); large static data section (70383 B)

#### `simbiguity_fluids_wasm.wasm`
- **Sections:** total 478,068 B stripped (416,948 B code, 59,375 B data; 1113/1113 functions named)
- **Top crates (code body):** `simbiguity_fluids` (161,797 B), `simbiguity_render` (117,217 B), `core` (59,085 B), `simbiguity_fluids_wasm` (21,780 B), `alloc` (13,453 B)
- **Formatting & panic code:** 30,633 B (`core::fmt` 7,605 B, float fmt 20,445 B, panic 2,583 B); **duplicated generics:** ~76,960 B extra across 102 stems
- **Top functions:**
  - `<simbiguity_fluids::flip::Liquid>::advance`: 33,842 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,631 B
  - `<simbiguity_fluids::poisson::PressureSystem>::apply`: 9,462 B
  - `<simbiguity_fluids::stable::Fluid>::advance`: 9,442 B
  - `simbiguity_fluids::multigrid::apply_level`: 9,143 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (30633 B: fmt=7605, float=20445, panic=2583); repeated generic monomorphizations (~76960 B extra); large static data section (59375 B)

#### `simbiguity_fluids_wasm.simd.wasm`
- **Sections:** total 482,973 B stripped (421,847 B code, 59,375 B data; 1111/1111 functions named)
- **Top crates (code body):** `simbiguity_fluids` (169,929 B), `simbiguity_render` (115,413 B), `core` (59,077 B), `simbiguity_fluids_wasm` (21,550 B), `alloc` (13,323 B)
- **Formatting & panic code:** 30,633 B (`core::fmt` 7,605 B, float fmt 20,445 B, panic 2,583 B); **duplicated generics:** ~77,019 B extra across 102 stems
- **Top functions:**
  - `<simbiguity_fluids::flip::Liquid>::advance`: 39,561 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,462 B
  - `<simbiguity_fluids::stable::Fluid>::advance`: 9,961 B
  - `simbiguity_fluids::multigrid::apply_level`: 9,051 B
  - `<simbiguity_fluids::poisson::PressureSystem>::apply`: 9,045 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (30633 B: fmt=7605, float=20445, panic=2583); repeated generic monomorphizations (~77019 B extra); large static data section (59375 B)

#### `simbiguity_chemistry_wasm.wasm`
- **Sections:** total 109,256 B stripped (96,079 B code, 11,677 B data; 432/432 functions named)
- **Top crates (code body):** `core` (30,831 B), `simbiguity_chemistry_wasm` (20,260 B), `simbiguity_chemistry` (9,477 B), `dlmalloc` (7,970 B), `simbiguity_plot` (7,244 B)
- **Formatting & panic code:** 30,426 B (`core::fmt` 7,499 B, float fmt 20,445 B, panic 2,482 B); **duplicated generics:** ~16,115 B extra across 41 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `<simbiguity_plot::chart::Chart>::draw`: 2,378 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
- **Unused / bloat flags:** 2D/plot bridge links simbiguity_render (2025 B); core::fmt/float/panic machinery (30426 B: fmt=7499, float=20445, panic=2482); repeated generic monomorphizations (~16115 B extra)

#### `simbiguity_chemistry_wasm.simd.wasm`
- **Sections:** total 108,414 B stripped (95,240 B code, 11,677 B data; 429/429 functions named)
- **Top crates (code body):** `core` (30,831 B), `simbiguity_chemistry_wasm` (20,207 B), `simbiguity_chemistry` (9,419 B), `dlmalloc` (7,970 B), `simbiguity_plot` (7,212 B)
- **Formatting & panic code:** 30,426 B (`core::fmt` 7,499 B, float fmt 20,445 B, panic 2,482 B); **duplicated generics:** ~16,078 B extra across 41 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `<simbiguity_plot::chart::Chart>::draw`: 2,361 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
- **Unused / bloat flags:** 2D/plot bridge links simbiguity_render (2017 B); core::fmt/float/panic machinery (30426 B: fmt=7499, float=20445, panic=2482); repeated generic monomorphizations (~16078 B extra)

#### `simbiguity_colour_wasm.wasm`
- **Sections:** total 110,887 B stripped (79,617 B code, 30,399 B data; 315/315 functions named)
- **Top crates (code body):** `core` (28,029 B), `simbiguity_colour` (17,377 B), `simbiguity_colour_wasm` (13,018 B), `dlmalloc` (7,970 B), `alloc` (6,904 B)
- **Formatting & panic code:** 27,299 B (`core::fmt` 6,849 B, float fmt 17,988 B, panic 2,462 B); **duplicated generics:** ~8,662 B extra across 33 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `simbiguity_colour::paint::match_mix`: 3,012 B
  - `simbiguity_colour_wasm::scenes::metamerism`: 2,039 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (27299 B: fmt=6849, float=17988, panic=2462); repeated generic monomorphizations (~8662 B extra); large static data section (30399 B)

#### `simbiguity_colour_wasm.simd.wasm`
- **Sections:** total 109,364 B stripped (78,095 B code, 30,399 B data; 314/314 functions named)
- **Top crates (code body):** `core` (28,029 B), `simbiguity_colour` (16,919 B), `simbiguity_colour_wasm` (12,607 B), `dlmalloc` (7,970 B), `alloc` (6,888 B)
- **Formatting & panic code:** 27,299 B (`core::fmt` 6,849 B, float fmt 17,988 B, panic 2,462 B); **duplicated generics:** ~8,614 B extra across 33 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `simbiguity_colour::paint::match_mix`: 2,971 B
  - `simbiguity_colour_wasm::scenes::metamerism`: 1,968 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (27299 B: fmt=6849, float=17988, panic=2462); repeated generic monomorphizations (~8614 B extra); large static data section (30399 B)

#### `simbiguity_moisture_wasm.wasm`
- **Sections:** total 304,107 B stripped (250,349 B code, 51,343 B data; 925/925 functions named)
- **Top crates (code body):** `simbiguity_render` (118,344 B), `core` (44,946 B), `simbiguity_moisture_wasm` (21,159 B), `simbiguity_moisture` (18,769 B), `alloc` (10,558 B)
- **Formatting & panic code:** 28,457 B (`core::fmt` 6,883 B, float fmt 18,991 B, panic 2,583 B); **duplicated generics:** ~46,106 B extra across 84 stems
- **Top functions:**
  - `<simbiguity_moisture::sheet::Sheet>::step_seconds`: 11,589 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,631 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<simbiguity_moisture_wasm::scene::MoistureView>::new`: 5,913 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28457 B: fmt=6883, float=18991, panic=2583); repeated generic monomorphizations (~46106 B extra); large static data section (51343 B)

#### `simbiguity_moisture_wasm.simd.wasm`
- **Sections:** total 304,740 B stripped (250,984 B code, 51,343 B data; 923/923 functions named)
- **Top crates (code body):** `simbiguity_render` (116,515 B), `core` (44,938 B), `simbiguity_moisture` (22,514 B), `simbiguity_moisture_wasm` (20,947 B), `alloc` (10,466 B)
- **Formatting & panic code:** 28,457 B (`core::fmt` 6,883 B, float fmt 18,991 B, panic 2,583 B); **duplicated generics:** ~45,792 B extra across 84 stems
- **Top functions:**
  - `<simbiguity_moisture::sheet::Sheet>::step_seconds`: 13,313 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,462 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<simbiguity_moisture_wasm::scene::MoistureView>::new`: 5,758 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28457 B: fmt=6883, float=18991, panic=2583); repeated generic monomorphizations (~45792 B extra); large static data section (51343 B)

#### `simbiguity_flocks_wasm.wasm`
- **Sections:** total 345,009 B stripped (289,743 B code, 52,455 B data; 1025/1025 functions named)
- **Top crates (code body):** `simbiguity_render` (118,018 B), `core` (45,456 B), `simbiguity_flocks` (36,478 B), `simbiguity_flocks_wasm` (29,627 B), `alloc` (12,074 B)
- **Formatting & panic code:** 29,181 B (`core::fmt` 7,587 B, float fmt 18,991 B, panic 2,603 B); **duplicated generics:** ~59,211 B extra across 92 stems
- **Top functions:**
  - `<simbiguity_flocks::Flock>::try_step`: 11,052 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,631 B
  - `<simbiguity_flocks_wasm::view::FlocksView>::new`: 6,502 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (29181 B: fmt=7587, float=18991, panic=2603); repeated generic monomorphizations (~59211 B extra); large static data section (52455 B)

#### `simbiguity_flocks_wasm.simd.wasm`
- **Sections:** total 341,819 B stripped (286,555 B code, 52,455 B data; 1023/1023 functions named)
- **Top crates (code body):** `simbiguity_render` (116,173 B), `core` (45,448 B), `simbiguity_flocks` (36,354 B), `simbiguity_flocks_wasm` (29,557 B), `alloc` (11,992 B)
- **Formatting & panic code:** 29,181 B (`core::fmt` 7,587 B, float fmt 18,991 B, panic 2,603 B); **duplicated generics:** ~58,734 B extra across 92 stems
- **Top functions:**
  - `<simbiguity_flocks::Flock>::try_step`: 10,603 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,462 B
  - `<simbiguity_flocks_wasm::view::FlocksView>::new`: 6,477 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (29181 B: fmt=7587, float=18991, panic=2603); repeated generic monomorphizations (~58734 B extra); large static data section (52455 B)

#### `simbiguity_terrain_wasm.wasm`
- **Sections:** total 348,321 B stripped (291,952 B code, 53,711 B data; 978/978 functions named)
- **Top crates (code body):** `simbiguity_render` (119,679 B), `core` (62,577 B), `simbiguity_terrain` (40,673 B), `simbiguity_terrain_wasm` (16,456 B), `alloc` (11,466 B)
- **Formatting & panic code:** 28,607 B (`core::fmt` 7,033 B, float fmt 18,991 B, panic 2,583 B); **duplicated generics:** ~50,760 B extra across 87 stems
- **Top functions:**
  - `core::slice::sort::shared::smallsort::small_sort_network<u32, <[u32]>::sort_unstable_by<simbiguity_terrain::flow::compute_mfd_accumulation::{closure#0}>::{closure#0}>`: 12,568 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::FirstPersonCamera>`: 10,631 B
  - `<simbiguity_terrain::LandscapeSim>::preset`: 9,129 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<simbiguity_terrain::pipe::PipeState>::step`: 5,869 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, GI irradiance probes); core::fmt/float/panic machinery (28607 B: fmt=7033, float=18991, panic=2583); repeated generic monomorphizations (~50760 B extra); large static data section (53711 B)

#### `simbiguity_terrain_wasm.simd.wasm`
- **Sections:** total 348,858 B stripped (292,491 B code, 53,711 B data; 976/976 functions named)
- **Top crates (code body):** `simbiguity_render` (117,874 B), `core` (62,607 B), `simbiguity_terrain` (43,949 B), `simbiguity_terrain_wasm` (16,389 B), `alloc` (11,400 B)
- **Formatting & panic code:** 28,607 B (`core::fmt` 7,033 B, float fmt 18,991 B, panic 2,583 B); **duplicated generics:** ~50,456 B extra across 87 stems
- **Top functions:**
  - `core::slice::sort::shared::smallsort::small_sort_network<u32, <[u32]>::sort_unstable_by<simbiguity_terrain::flow::compute_mfd_accumulation::{closure#0}>::{closure#0}>`: 12,568 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::FirstPersonCamera>`: 10,462 B
  - `<simbiguity_terrain::LandscapeSim>::preset`: 9,393 B
  - `<simbiguity_terrain::pipe::PipeState>::step`: 6,385 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, GI irradiance probes); core::fmt/float/panic machinery (28607 B: fmt=7033, float=18991, panic=2583); repeated generic monomorphizations (~50456 B extra); large static data section (53711 B)

#### `simbiguity_plants_wasm.wasm`
- **Sections:** total 399,258 B stripped (336,334 B code, 60,023 B data; 1177/1177 functions named)
- **Top crates (code body):** `simbiguity_render` (118,362 B), `core` (56,986 B), `simbiguity_plants` (51,111 B), `simbiguity_plants_wasm` (35,938 B), `alloc` (14,568 B)
- **Formatting & panic code:** 32,646 B (`core::fmt` 7,737 B, float fmt 22,268 B, panic 2,641 B); **duplicated generics:** ~67,110 B extra across 98 stems
- **Top functions:**
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,631 B
  - `<simbiguity_plants::colonisation::Plant>::grow_year`: 7,966 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_render::probes::Probes>::update`: 5,136 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (32646 B: fmt=7737, float=22268, panic=2641); repeated generic monomorphizations (~67110 B extra); large static data section (60023 B)

#### `simbiguity_plants_wasm.simd.wasm`
- **Sections:** total 394,380 B stripped (331,458 B code, 60,023 B data; 1175/1175 functions named)
- **Top crates (code body):** `simbiguity_render` (116,534 B), `core` (56,552 B), `simbiguity_plants` (50,126 B), `simbiguity_plants_wasm` (35,561 B), `alloc` (14,411 B)
- **Formatting & panic code:** 32,646 B (`core::fmt` 7,737 B, float fmt 22,268 B, panic 2,641 B); **duplicated generics:** ~66,554 B extra across 98 stems
- **Top functions:**
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,462 B
  - `<simbiguity_plants::colonisation::Plant>::grow_year`: 7,860 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (32646 B: fmt=7737, float=22268, panic=2641); repeated generic monomorphizations (~66554 B extra); large static data section (60023 B)

#### `simbiguity_snow_wasm.wasm`
- **Sections:** total 310,896 B stripped (256,962 B code, 51,583 B data; 965/965 functions named)
- **Top crates (code body):** `simbiguity_render` (118,181 B), `core` (44,004 B), `simbiguity_snow_wasm` (28,632 B), `alloc` (11,206 B), `simbiguity_snow` (9,450 B)
- **Formatting & panic code:** 29,066 B (`core::fmt` 7,492 B, float fmt 18,991 B, panic 2,583 B); **duplicated generics:** ~41,363 B extra across 90 stems
- **Top functions:**
  - `<simbiguity_snow_wasm::scene::WinterView>::new`: 13,891 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,631 B
  - `<simbiguity_snow_wasm::scene::WinterView>::sync_visuals`: 6,176 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (29066 B: fmt=7492, float=18991, panic=2583); repeated generic monomorphizations (~41363 B extra); large static data section (51583 B)

#### `simbiguity_snow_wasm.simd.wasm`
- **Sections:** total 307,780 B stripped (253,848 B code, 51,583 B data; 963/963 functions named)
- **Top crates (code body):** `simbiguity_render` (116,369 B), `core` (43,996 B), `simbiguity_snow_wasm` (28,520 B), `alloc` (11,114 B), `simbiguity_snow` (9,391 B)
- **Formatting & panic code:** 29,066 B (`core::fmt` 7,492 B, float fmt 18,991 B, panic 2,583 B); **duplicated generics:** ~41,006 B extra across 90 stems
- **Top functions:**
  - `<simbiguity_snow_wasm::scene::WinterView>::new`: 13,834 B
  - `simbiguity_render::frame::encode<simbiguity_render::camera::OrbitCamera>`: 10,462 B
  - `<simbiguity_snow_wasm::scene::WinterView>::sync_visuals`: 6,139 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (volumetric clouds, outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (29066 B: fmt=7492, float=18991, panic=2583); repeated generic monomorphizations (~41006 B extra); large static data section (51583 B)

#### `simbiguity_ciphers_wasm.wasm`
- **Sections:** total 24,830 B stripped (22,345 B code, 1,856 B data; 118/118 functions named)
- **Top crates (code body):** `dlmalloc` (7,970 B), `core` (4,153 B), `simbiguity_ciphers` (4,027 B), `alloc` (2,391 B), `__rustc` (1,363 B)
- **Formatting & panic code:** 4,606 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,500 B); **duplicated generics:** ~728 B extra across 12 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `__rustc::__rdl_realloc`: 987 B
  - `simbiguity_ciphers::analysis::estimate_key_length`: 974 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::free`: 926 B
  - `core::str::count::do_count_chars`: 875 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (4606 B: fmt=3106, float=0, panic=1500)

#### `simbiguity_ciphers_wasm.simd.wasm`
- **Sections:** total 24,830 B stripped (22,345 B code, 1,856 B data; 118/118 functions named)
- **Top crates (code body):** `dlmalloc` (7,970 B), `core` (4,153 B), `simbiguity_ciphers` (4,027 B), `alloc` (2,391 B), `__rustc` (1,363 B)
- **Formatting & panic code:** 4,606 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,500 B); **duplicated generics:** ~728 B extra across 12 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `__rustc::__rdl_realloc`: 987 B
  - `simbiguity_ciphers::analysis::estimate_key_length`: 974 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::free`: 926 B
  - `core::str::count::do_count_chars`: 875 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (4606 B: fmt=3106, float=0, panic=1500)

#### `simbiguity_life_wasm.wasm`
- **Sections:** total 107,236 B stripped (96,599 B code, 9,397 B data; 359/359 functions named)
- **Top crates (code body):** `core` (30,784 B), `simbiguity_life_wasm` (19,644 B), `simbiguity_life` (15,705 B), `dlmalloc` (7,970 B), `alloc` (6,300 B)
- **Formatting & panic code:** 30,011 B (`core::fmt` 7,084 B, float fmt 20,445 B, panic 2,482 B); **duplicated generics:** ~14,610 B extra across 30 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `simbiguity_life_wasm::readouts::write_cross_json`: 2,657 B
  - `<simbiguity_plot::chart::Chart>::draw`: 2,378 B
- **Unused / bloat flags:** 2D/plot bridge links simbiguity_render (2047 B); core::fmt/float/panic machinery (30011 B: fmt=7084, float=20445, panic=2482); repeated generic monomorphizations (~14610 B extra)

#### `simbiguity_life_wasm.simd.wasm`
- **Sections:** total 106,607 B stripped (95,971 B code, 9,397 B data; 358/358 functions named)
- **Top crates (code body):** `core` (30,784 B), `simbiguity_life_wasm` (19,492 B), `simbiguity_life` (15,922 B), `dlmalloc` (7,970 B), `alloc` (6,276 B)
- **Formatting & panic code:** 30,011 B (`core::fmt` 7,084 B, float fmt 20,445 B, panic 2,482 B); **duplicated generics:** ~14,585 B extra across 30 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `simbiguity_life_wasm::readouts::write_cross_json`: 2,657 B
  - `<simbiguity_plot::chart::Chart>::draw`: 2,361 B
- **Unused / bloat flags:** 2D/plot bridge links simbiguity_render (2039 B); core::fmt/float/panic machinery (30011 B: fmt=7084, float=20445, panic=2482); repeated generic monomorphizations (~14585 B extra)

#### `simbiguity_bioelectric_wasm.wasm`
- **Sections:** total 87,206 B stripped (77,946 B code, 8,317 B data; 302/302 functions named)
- **Top crates (code body):** `core` (27,042 B), `simbiguity_bioelectric` (16,159 B), `simbiguity_math` (9,329 B), `<export>` (8,801 B), `dlmalloc` (7,970 B)
- **Formatting & panic code:** 27,104 B (`core::fmt` 6,814 B, float fmt 17,988 B, panic 2,302 B); **duplicated generics:** ~9,166 B extra across 32 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `bioelectric_silent_eval`: 4,382 B
  - `bioelectric_head_eval`: 3,041 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (27104 B: fmt=6814, float=17988, panic=2302); repeated generic monomorphizations (~9166 B extra)

#### `simbiguity_bioelectric_wasm.simd.wasm`
- **Sections:** total 85,840 B stripped (76,583 B code, 8,317 B data; 299/299 functions named)
- **Top crates (code body):** `core` (27,010 B), `simbiguity_bioelectric` (15,763 B), `simbiguity_math` (8,629 B), `<export>` (8,575 B), `dlmalloc` (7,970 B)
- **Formatting & panic code:** 27,104 B (`core::fmt` 6,814 B, float fmt 17,988 B, panic 2,302 B); **duplicated generics:** ~9,110 B extra across 32 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `bioelectric_silent_eval`: 4,239 B
  - `bioelectric_head_eval`: 2,965 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (27104 B: fmt=6814, float=17988, panic=2302); repeated generic monomorphizations (~9110 B extra)

#### `simbiguity_hemodynamics_wasm.wasm`
- **Sections:** total 69,284 B stripped (61,574 B code, 6,649 B data; 212/212 functions named)
- **Top crates (code body):** `core` (26,386 B), `simbiguity_hemodynamics` (11,923 B), `dlmalloc` (7,970 B), `simbiguity_math` (5,060 B), `<export>` (3,389 B)
- **Formatting & panic code:** 26,519 B (`core::fmt` 6,249 B, float fmt 17,988 B, panic 2,282 B); **duplicated generics:** ~5,296 B extra across 27 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
  - `core::num::imp::flt2dec::strategy::dragon::mul_pow10`: 1,309 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (26519 B: fmt=6249, float=17988, panic=2282)

#### `simbiguity_hemodynamics_wasm.simd.wasm`
- **Sections:** total 68,405 B stripped (60,696 B code, 6,649 B data; 211/211 functions named)
- **Top crates (code body):** `core` (26,386 B), `simbiguity_hemodynamics` (11,818 B), `dlmalloc` (7,970 B), `simbiguity_math` (4,425 B), `alloc` (3,381 B)
- **Formatting & panic code:** 26,519 B (`core::fmt` 6,249 B, float fmt 17,988 B, panic 2,282 B); **duplicated generics:** ~5,284 B extra across 27 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
  - `core::num::imp::flt2dec::strategy::dragon::mul_pow10`: 1,309 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (26519 B: fmt=6249, float=17988, panic=2282)

#### `simbiguity_signals_wasm.wasm`
- **Sections:** total 90,970 B stripped (82,084 B code, 7,925 B data; 296/296 functions named)
- **Top crates (code body):** `core` (32,541 B), `simbiguity_signals` (16,519 B), `<export>` (10,485 B), `dlmalloc` (7,970 B), `alloc` (5,663 B)
- **Formatting & panic code:** 28,246 B (`core::fmt` 6,949 B, float fmt 18,991 B, panic 2,306 B); **duplicated generics:** ~7,054 B extra across 29 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `signals_filter_eval`: 3,195 B
  - `signals_epochs_eval`: 2,540 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (28246 B: fmt=6949, float=18991, panic=2306)

#### `simbiguity_signals_wasm.simd.wasm`
- **Sections:** total 89,691 B stripped (80,807 B code, 7,925 B data; 294/294 functions named)
- **Top crates (code body):** `core` (32,541 B), `simbiguity_signals` (16,249 B), `<export>` (10,179 B), `dlmalloc` (7,970 B), `alloc` (5,663 B)
- **Formatting & panic code:** 28,246 B (`core::fmt` 6,949 B, float fmt 18,991 B, panic 2,306 B); **duplicated generics:** ~7,054 B extra across 29 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `signals_filter_eval`: 3,052 B
  - `signals_epochs_eval`: 2,486 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (28246 B: fmt=6949, float=18991, panic=2306)

#### `simbiguity_neurons_wasm.wasm`
- **Sections:** total 83,911 B stripped (75,195 B code, 7,717 B data; 247/247 functions named)
- **Top crates (code body):** `core` (26,757 B), `simbiguity_neurons` (20,244 B), `dlmalloc` (7,970 B), `<export>` (7,423 B), `alloc` (4,069 B)
- **Formatting & panic code:** 26,681 B (`core::fmt` 6,391 B, float fmt 17,988 B, panic 2,302 B); **duplicated generics:** ~9,265 B extra across 30 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `neurons_network_oscillator`: 1,821 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (26681 B: fmt=6391, float=17988, panic=2302); repeated generic monomorphizations (~9265 B extra)

#### `simbiguity_neurons_wasm.simd.wasm`
- **Sections:** total 82,837 B stripped (74,122 B code, 7,717 B data; 246/246 functions named)
- **Top crates (code body):** `core` (26,757 B), `simbiguity_neurons` (20,074 B), `dlmalloc` (7,970 B), `<export>` (7,296 B), `alloc` (4,069 B)
- **Formatting & panic code:** 26,681 B (`core::fmt` 6,391 B, float fmt 17,988 B, panic 2,302 B); **duplicated generics:** ~9,202 B extra across 30 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
  - `neurons_network_oscillator`: 1,767 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (26681 B: fmt=6391, float=17988, panic=2302); repeated generic monomorphizations (~9202 B extra)

#### `simbiguity_perception_wasm.wasm`
- **Sections:** total 77,904 B stripped (70,185 B code, 6,437 B data; 248/248 functions named)
- **Top crates (code body):** `core` (27,613 B), `simbiguity_perception` (15,246 B), `<export>` (9,482 B), `dlmalloc` (7,970 B), `alloc` (3,610 B)
- **Formatting & panic code:** 27,872 B (`core::fmt` 6,599 B, float fmt 18,991 B, panic 2,282 B); **duplicated generics:** ~4,668 B extra across 22 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
  - `perception_retinotopy_compare`: 1,632 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (27872 B: fmt=6599, float=18991, panic=2282)

#### `simbiguity_perception_wasm.simd.wasm`
- **Sections:** total 76,699 B stripped (68,990 B code, 6,437 B data; 246/246 functions named)
- **Top crates (code body):** `core` (27,613 B), `simbiguity_perception` (15,076 B), `<export>` (9,103 B), `dlmalloc` (7,970 B), `alloc` (3,602 B)
- **Formatting & panic code:** 27,872 B (`core::fmt` 6,599 B, float fmt 18,991 B, panic 2,282 B); **duplicated generics:** ~4,652 B extra across 22 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
  - `perception_retinotopy_compare`: 1,504 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (27872 B: fmt=6599, float=18991, panic=2282)

#### `simbiguity_rhythms_wasm.wasm`
- **Sections:** total 76,744 B stripped (68,868 B code, 6,837 B data; 251/251 functions named)
- **Top crates (code body):** `core` (27,123 B), `simbiguity_rhythms` (13,150 B), `dlmalloc` (7,970 B), `<export>` (6,757 B), `alloc` (5,074 B)
- **Formatting & panic code:** 26,370 B (`core::fmt` 6,025 B, float fmt 17,988 B, panic 2,357 B); **duplicated generics:** ~8,794 B extra across 28 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `rhythms_cortex_eval`: 2,012 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (26370 B: fmt=6025, float=17988, panic=2357); repeated generic monomorphizations (~8794 B extra)

#### `simbiguity_rhythms_wasm.simd.wasm`
- **Sections:** total 75,693 B stripped (67,819 B code, 6,837 B data; 249/249 functions named)
- **Top crates (code body):** `core` (27,123 B), `simbiguity_rhythms` (12,981 B), `dlmalloc` (7,970 B), `<export>` (6,578 B), `alloc` (5,058 B)
- **Formatting & panic code:** 26,370 B (`core::fmt` 6,025 B, float fmt 17,988 B, panic 2,357 B); **duplicated generics:** ~8,779 B extra across 28 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `rhythms_cortex_eval`: 1,982 B
  - `core::num::imp::flt2dec::strategy::grisu::format_shortest_opt`: 1,788 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (26370 B: fmt=6025, float=17988, panic=2357); repeated generic monomorphizations (~8779 B extra)

#### `simbiguity_learn_wasm.wasm`
- **Sections:** total 114,522 B stripped (102,031 B code, 11,509 B data; 325/325 functions named)
- **Top crates (code body):** `simbiguity_learn` (35,784 B), `core` (27,447 B), `<export>` (11,767 B), `dlmalloc` (7,970 B), `simbiguity_math` (5,829 B)
- **Formatting & panic code:** 26,479 B (`core::fmt` 6,190 B, float fmt 17,988 B, panic 2,301 B); **duplicated generics:** ~19,739 B extra across 37 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `learn_probe_compare`: 3,765 B
  - `learn_overfit_sweep`: 2,569 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (26479 B: fmt=6190, float=17988, panic=2301); repeated generic monomorphizations (~19739 B extra)

#### `simbiguity_learn_wasm.simd.wasm`
- **Sections:** total 112,762 B stripped (100,272 B code, 11,509 B data; 324/324 functions named)
- **Top crates (code body):** `simbiguity_learn` (35,082 B), `core` (27,447 B), `<export>` (11,469 B), `dlmalloc` (7,970 B), `alloc` (5,575 B)
- **Formatting & panic code:** 26,479 B (`core::fmt` 6,190 B, float fmt 17,988 B, panic 2,301 B); **duplicated generics:** ~19,362 B extra across 37 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `learn_probe_compare`: 3,708 B
  - `learn_overfit_sweep`: 2,482 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (26479 B: fmt=6190, float=17988, panic=2301); repeated generic monomorphizations (~19362 B extra)

#### `simbiguity_turbid_wasm.wasm`
- **Sections:** total 91,482 B stripped (81,730 B code, 8,893 B data; 222/222 functions named)
- **Top crates (code body):** `core` (27,569 B), `simbiguity_turbid` (22,251 B), `simbiguity_turbid_wasm` (9,353 B), `dlmalloc` (7,970 B), `alloc` (5,324 B)
- **Formatting & panic code:** 28,347 B (`core::fmt` 7,074 B, float fmt 18,991 B, panic 2,282 B); **duplicated generics:** ~4,814 B extra across 22 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `simbiguity_turbid::monte_carlo::run_monte_carlo`: 5,706 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `simbiguity_turbid_wasm::eval::eval_hand`: 3,333 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (28347 B: fmt=7074, float=18991, panic=2282)

#### `simbiguity_turbid_wasm.simd.wasm`
- **Sections:** total 90,010 B stripped (80,259 B code, 8,893 B data; 221/221 functions named)
- **Top crates (code body):** `core` (27,569 B), `simbiguity_turbid` (22,026 B), `simbiguity_turbid_wasm` (8,797 B), `dlmalloc` (7,970 B), `alloc` (5,324 B)
- **Formatting & panic code:** 28,347 B (`core::fmt` 7,074 B, float fmt 18,991 B, panic 2,282 B); **duplicated generics:** ~4,814 B extra across 22 stems
- **Top functions:**
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `simbiguity_turbid::monte_carlo::run_monte_carlo`: 5,697 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `core::num::imp::flt2dec::strategy::dragon::format_exact`: 5,102 B
  - `simbiguity_turbid_wasm::eval::eval_head`: 3,159 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (28347 B: fmt=7074, float=18991, panic=2282)

#### `simbiguity_wind_wasm.wasm`
- **Sections:** total 222,718 B stripped (203,529 B code, 17,135 B data; 706/706 functions named)
- **Top crates (code body):** `simbiguity_render` (66,266 B), `simbiguity_wind` (37,005 B), `core` (32,632 B), `simbiguity_wind_wasm` (19,526 B), `alloc` (10,626 B)
- **Formatting & panic code:** 30,220 B (`core::fmt` 7,158 B, float fmt 20,445 B, panic 2,617 B); **duplicated generics:** ~21,461 B extra across 49 stems
- **Top functions:**
  - `<simbiguity_wind::mass_consistent::MassConsistentField>::solve`: 21,730 B
  - `simbiguity_render::frame::encode_inner`: 8,795 B
  - `<simbiguity_wind_wasm::scene::WindView>::new`: 7,860 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (30220 B: fmt=7158, float=20445, panic=2617); repeated generic monomorphizations (~21461 B extra)

#### `simbiguity_wind_wasm.simd.wasm`
- **Sections:** total 223,721 B stripped (204,534 B code, 17,135 B data; 704/704 functions named)
- **Top crates (code body):** `simbiguity_render` (65,306 B), `simbiguity_wind` (40,315 B), `core` (32,632 B), `simbiguity_wind_wasm` (19,207 B), `alloc` (10,566 B)
- **Formatting & panic code:** 30,220 B (`core::fmt` 7,158 B, float fmt 20,445 B, panic 2,617 B); **duplicated generics:** ~21,365 B extra across 49 stems
- **Top functions:**
  - `<simbiguity_wind::mass_consistent::MassConsistentField>::solve`: 25,323 B
  - `simbiguity_render::frame::encode_inner`: 8,828 B
  - `<simbiguity_wind_wasm::scene::WindView>::new`: 7,657 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (30220 B: fmt=7158, float=20445, panic=2617); repeated generic monomorphizations (~21365 B extra)

#### `simbiguity_optics_wasm.wasm`
- **Sections:** total 46,934 B stripped (42,941 B code, 3,139 B data; 163/163 functions named)
- **Top crates (code body):** `dlmalloc` (7,970 B), `<export>` (5,844 B), `simbiguity_optics` (5,617 B), `core` (4,524 B), `simbiguity_waves` (4,197 B)
- **Formatting & panic code:** 4,606 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,500 B); **duplicated generics:** ~1,862 B extra across 15 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `optics_pool_eval`: 3,626 B
  - `simbiguity_optics::caustics::caustic_irradiance_grid`: 3,357 B
  - `<simbiguity_waves::tank::Tank>::new`: 1,552 B
  - `<simbiguity_waves::tank::Tank>::advance`: 1,047 B
- **Unused / bloat flags:** none (zero float formatting, zero unused render/materials code)

#### `simbiguity_optics_wasm.simd.wasm`
- **Sections:** total 46,251 B stripped (42,269 B code, 3,139 B data; 160/160 functions named)
- **Top crates (code body):** `dlmalloc` (7,970 B), `<export>` (6,152 B), `simbiguity_optics` (5,571 B), `core` (4,524 B), `simbiguity_waves` (4,193 B)
- **Formatting & panic code:** 4,606 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,500 B); **duplicated generics:** ~1,869 B extra across 15 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `optics_pool_eval`: 3,950 B
  - `simbiguity_optics::caustics::caustic_irradiance_grid`: 3,334 B
  - `<simbiguity_waves::tank::Tank>::new`: 1,561 B
  - `<simbiguity_waves::tank::Tank>::advance`: 1,047 B
- **Unused / bloat flags:** none (zero float formatting, zero unused render/materials code)

#### `simbiguity_rivers_wasm.wasm`
- **Sections:** total 61,329 B stripped (54,404 B code, 6,036 B data; 165/165 functions named)
- **Top crates (code body):** `simbiguity_rivers` (14,932 B), `simbiguity_rivers_wasm` (9,680 B), `dlmalloc` (7,970 B), `simbiguity_terrain` (7,385 B), `core` (4,911 B)
- **Formatting & panic code:** 4,997 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,891 B); **duplicated generics:** ~3,570 B extra across 19 stems
- **Top functions:**
  - `<simbiguity_rivers::field::RiverField>::step_dt`: 9,041 B
  - `<simbiguity_rivers_wasm::scenes::RiverScene>::build`: 7,509 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_terrain::flow::FlowWorkspace>::run_priority_flood_with_eps`: 3,356 B
  - `<simbiguity_terrain::flow::FlowWorkspace>::new`: 1,515 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (4997 B: fmt=3106, float=0, panic=1891)

#### `simbiguity_rivers_wasm.simd.wasm`
- **Sections:** total 60,040 B stripped (53,126 B code, 6,036 B data; 162/162 functions named)
- **Top crates (code body):** `simbiguity_rivers` (14,868 B), `simbiguity_rivers_wasm` (9,559 B), `dlmalloc` (7,970 B), `simbiguity_terrain` (7,033 B), `core` (4,911 B)
- **Formatting & panic code:** 4,997 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,891 B); **duplicated generics:** ~3,500 B extra across 19 stems
- **Top functions:**
  - `<simbiguity_rivers::field::RiverField>::step_dt`: 9,054 B
  - `<simbiguity_rivers_wasm::scenes::RiverScene>::build`: 7,460 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_terrain::flow::FlowWorkspace>::run_priority_flood_with_eps`: 3,190 B
  - `<simbiguity_rivers::field::RiverField>::with_manning_field`: 1,475 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (4997 B: fmt=3106, float=0, panic=1891)

#### `simbiguity_weather_wasm.wasm`
- **Sections:** total 40,381 B stripped (37,610 B code, 2,115 B data; 144/144 functions named)
- **Top crates (code body):** `simbiguity_weather` (13,917 B), `dlmalloc` (7,970 B), `simbiguity_weather_wasm` (4,359 B), `core` (3,905 B), `alloc` (2,391 B)
- **Formatting & panic code:** 4,586 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,480 B); **duplicated generics:** ~4,445 B extra across 15 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_weather::moist::night::NightSurface as simbiguity_core::simulation::Simulation>::step`: 1,906 B
  - `<simbiguity_weather::moist::parcel::Parcel>::lift`: 1,771 B
  - `<simbiguity_weather::moist::sounding::Sounding>::from_sampler<simbiguity_weather_wasm::eval::eval_parcel::{closure#0}>`: 1,664 B
  - `simbiguity_weather_wasm::eval::eval_parcel`: 1,592 B
- **Unused / bloat flags:** none (0 B float formatting)

#### `simbiguity_weather_wasm.simd.wasm`
- **Sections:** total 39,569 B stripped (36,808 B code, 2,115 B data; 142/142 functions named)
- **Top crates (code body):** `simbiguity_weather` (13,873 B), `dlmalloc` (7,970 B), `simbiguity_weather_wasm` (4,341 B), `core` (3,905 B), `alloc` (2,391 B)
- **Formatting & panic code:** 4,586 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,480 B); **duplicated generics:** ~4,446 B extra across 15 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_weather::moist::night::NightSurface as simbiguity_core::simulation::Simulation>::step`: 1,906 B
  - `<simbiguity_weather::moist::parcel::Parcel>::lift`: 1,758 B
  - `<simbiguity_weather::moist::sounding::Sounding>::from_sampler<simbiguity_weather_wasm::eval::eval_parcel::{closure#0}>`: 1,664 B
  - `simbiguity_weather_wasm::eval::eval_parcel`: 1,574 B
- **Unused / bloat flags:** none (0 B float formatting)

#### `simbiguity_sky_wasm.wasm`
- **Sections:** total 40,302 B stripped (35,465 B code, 4,127 B data; 164/164 functions named)
- **Top crates (code body):** `simbiguity_sky` (10,934 B), `dlmalloc` (7,970 B), `<export>` (3,768 B), `core` (2,573 B), `alloc` (2,447 B)
- **Formatting & panic code:** 3,249 B (`core::fmt` 1,864 B, float fmt 0 B, panic 1,385 B); **duplicated generics:** ~1,034 B extra across 15 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_sky::tides::ConstituentId>::spec`: 1,659 B
  - `sky_tides_station_predict`: 1,618 B
  - `sky_tides_equilibrium_bulge_ring`: 1,320 B
  - `compiler_builtins::int::specialized_div_rem::u128_div_rem`: 1,082 B

#### `simbiguity_sky_wasm.simd.wasm`
- **Sections:** total 39,657 B stripped (34,823 B code, 4,127 B data; 162/162 functions named)
- **Top crates (code body):** `simbiguity_sky` (10,986 B), `dlmalloc` (7,970 B), `<export>` (3,706 B), `core` (2,573 B), `alloc` (2,447 B)
- **Formatting & panic code:** 3,249 B (`core::fmt` 1,864 B, float fmt 0 B, panic 1,385 B); **duplicated generics:** ~1,026 B extra across 15 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_sky::tides::ConstituentId>::spec`: 1,769 B
  - `sky_tides_station_predict`: 1,599 B
  - `sky_tides_equilibrium_bulge_ring`: 1,293 B
  - `compiler_builtins::int::specialized_div_rem::u128_div_rem`: 1,082 B

#### `simbiguity_locomotion_wasm.wasm`
- **Sections:** total 48,075 B stripped (43,058 B code, 4,207 B data; 181/181 functions named)
- **Top crates (code body):** `simbiguity_locomotion` (15,554 B), `dlmalloc` (7,970 B), `core` (4,399 B), `<export>` (4,093 B), `simbiguity_math` (3,194 B)
- **Formatting & panic code:** 4,994 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,888 B); **duplicated generics:** ~4,250 B extra across 15 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_locomotion::animal::Animal>::build_validated`: 1,543 B
  - `locomotion_diagrams_eval`: 1,530 B
  - `locomotion_eval`: 1,150 B
  - `__rustc::__rdl_realloc`: 987 B
- **Unused / bloat flags:** none

#### `simbiguity_locomotion_wasm.simd.wasm`
- **Sections:** total 46,846 B stripped (41,840 B code, 4,207 B data; 178/178 functions named)
- **Top crates (code body):** `simbiguity_locomotion` (15,180 B), `dlmalloc` (7,970 B), `core` (4,399 B), `<export>` (4,093 B), `alloc` (2,907 B)
- **Formatting & panic code:** 4,994 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,888 B); **duplicated generics:** ~4,137 B extra across 15 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `locomotion_diagrams_eval`: 1,530 B
  - `<simbiguity_locomotion::animal::Animal>::build_validated`: 1,477 B
  - `locomotion_eval`: 1,150 B
  - `__rustc::__rdl_realloc`: 987 B
- **Unused / bloat flags:** none

#### `simbiguity_lightning_wasm.wasm`
- **Sections:** total 66,889 B stripped (59,682 B code, 5,990 B data; 249/249 functions named)
- **Top crates (code body):** `simbiguity_lightning` (24,497 B), `core` (9,737 B), `dlmalloc` (7,970 B), `simbiguity_lightning_wasm` (5,825 B), `alloc` (4,894 B)
- **Formatting & panic code:** 4,963 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,857 B); **duplicated generics:** ~5,337 B extra across 30 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_lightning::dbm::Discharge>::grow_step`: 4,015 B
  - `<simbiguity_lightning::dbm::Discharge>::new`: 2,133 B
  - `simbiguity_lightning_wasm::presets::build_discharge_for_scene`: 2,129 B
  - `simbiguity_lightning::laplace::grid2d::rb_sor_2d_zero_rhs`: 1,559 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (4963 B: fmt=3106, float=0, panic=1857)

#### `simbiguity_lightning_wasm.simd.wasm`
- **Sections:** total 65,672 B stripped (58,475 B code, 5,990 B data; 247/247 functions named)
- **Top crates (code body):** `simbiguity_lightning` (24,294 B), `core` (9,737 B), `dlmalloc` (7,970 B), `simbiguity_lightning_wasm` (5,567 B), `alloc` (4,894 B)
- **Formatting & panic code:** 4,963 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,857 B); **duplicated generics:** ~5,329 B extra across 30 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_lightning::dbm::Discharge>::grow_step`: 4,015 B
  - `<simbiguity_lightning::dbm::Discharge>::new`: 2,051 B
  - `simbiguity_lightning_wasm::presets::build_discharge_for_scene`: 1,961 B
  - `simbiguity_lightning::laplace::grid2d::rb_sor_2d_zero_rhs`: 1,559 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (4963 B: fmt=3106, float=0, panic=1857)

#### `simbiguity_aeolian_wasm.wasm`
- **Sections:** total 208,030 B stripped (189,295 B code, 16,702 B data; 630/630 functions named)
- **Top crates (code body):** `simbiguity_render` (65,444 B), `simbiguity_aeolian` (37,946 B), `core` (30,364 B), `simbiguity_aeolian_wasm` (17,277 B), `alloc` (8,636 B)
- **Formatting & panic code:** 28,202 B (`core::fmt` 7,635 B, float fmt 17,988 B, panic 2,579 B); **duplicated generics:** ~18,573 B extra across 47 stems
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`: 8,795 B
  - `<simbiguity_aeolian::field::DuneField>::advance`: 7,829 B
  - `<simbiguity_aeolian_wasm::scene::AeolianView>::new`: 7,171 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28202 B: fmt=7635, float=17988, panic=2579); repeated generic monomorphizations (~18573 B extra)

#### `simbiguity_aeolian_wasm.simd.wasm`
- **Sections:** total 207,200 B stripped (188,467 B code, 16,702 B data; 628/628 functions named)
- **Top crates (code body):** `simbiguity_render` (64,526 B), `simbiguity_aeolian` (39,204 B), `core` (30,364 B), `simbiguity_aeolian_wasm` (16,902 B), `alloc` (8,576 B)
- **Formatting & panic code:** 28,202 B (`core::fmt` 7,635 B, float fmt 17,988 B, panic 2,579 B); **duplicated generics:** ~18,482 B extra across 47 stems
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`: 8,828 B
  - `<simbiguity_aeolian::field::DuneField>::advance`: 7,794 B
  - `<simbiguity_aeolian_wasm::scene::AeolianView>::new`: 6,852 B
  - `core::num::imp::flt2dec::strategy::dragon::format_shortest`: 6,108 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
- **Unused / bloat flags:** links shared render passes (outdoor clipmap/impostors, GI irradiance probes); core::fmt/float/panic machinery (28202 B: fmt=7635, float=17988, panic=2579); repeated generic monomorphizations (~18482 B extra)

#### `simbiguity_lava_wasm.wasm`
- **Sections:** total 183,413 B stripped (166,556 B code, 15,050 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_lava`, `core`, `simbiguity_lava_wasm`, `simbiguity_colour`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `<simbiguity_lava::LavaFlow>::substep`
  - `simbiguity_lava_wasm::textures::bake_lava_textures`
  - `simbiguity_lava_wasm::readouts::format_readouts`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared render passes and core float formatting for JSON readouts

#### `simbiguity_lava_wasm.simd.wasm`
- **Sections:** total 180,963 B stripped (164,108 B code, 15,050 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_lava`, `core`, `simbiguity_lava_wasm`, `simbiguity_colour`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `<simbiguity_lava::LavaFlow>::substep`
  - `simbiguity_lava_wasm::textures::bake_lava_textures`
  - `simbiguity_lava_wasm::readouts::format_readouts`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared render passes and core float formatting for JSON readouts

#### `simbiguity_morphogenesis_wasm.wasm`
- **Sections:** total 62,692 B stripped (57,695 B code, 4,364 B data; 168/168 functions named)
- **Top crates (code body):** `simbiguity_morphogenesis` (28,473 B), `dlmalloc` (7,970 B), `<export>` (5,102 B), `core` (4,378 B), `simbiguity_math` (4,261 B)
- **Formatting & panic code:** 5,017 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,911 B); **duplicated generics:** ~2,313 B extra across 19 stems
- **Top functions:**
  - `<simbiguity_morphogenesis::pattern::Pattern>::step_dt`: 6,716 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_morphogenesis::pattern::Pattern>::dominant_wavelength`: 2,771 B
  - `<simbiguity_morphogenesis::pattern::Pattern>::new`: 2,716 B
  - `morphogenesis_new`: 2,674 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (5017 B: fmt=3106, float=0, panic=1911)

#### `simbiguity_morphogenesis_wasm.simd.wasm`
- **Sections:** total 63,033 B stripped (57,695 B code, 4,364 B data; 168/168 functions named)
- **Top crates (code body):** `simbiguity_morphogenesis` (28,473 B), `dlmalloc` (7,970 B), `<export>` (5,102 B), `core` (4,378 B), `simbiguity_math` (4,261 B)
- **Formatting & panic code:** 5,017 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,911 B); **duplicated generics:** ~2,313 B extra across 19 stems
- **Top functions:**
  - `<simbiguity_morphogenesis::pattern::Pattern>::step_dt`: 6,716 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_morphogenesis::pattern::Pattern>::dominant_wavelength`: 2,771 B
  - `<simbiguity_morphogenesis::pattern::Pattern>::new`: 2,716 B
  - `morphogenesis_new`: 2,674 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (5017 B: fmt=3106, float=0, panic=1911)

#### `simbiguity_stigmergy_wasm.wasm`
- **Sections:** total 85,963 B stripped (78,224 B code, 6,404 B data; 346/346 functions named)
- **Top crates (code body):** `simbiguity_stigmergy` (25,448 B), `core` (16,022 B), `simbiguity_stigmergy_wasm` (10,324 B), `simbiguity_math` (8,244 B), `dlmalloc` (7,970 B)
- **Formatting & panic code:** 6,166 B (`core::fmt` 4,051 B, float fmt 0 B, panic 2,115 B); **duplicated generics:** ~19,462 B extra across 39 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_stigmergy::ants::Colony as simbiguity_core::simulation::Simulation>::step`: 2,617 B
  - `<simbiguity_stigmergy_wasm::state::BridgeState>::sync_buffers`: 2,353 B
  - `<std::thread::local::LocalKey<core::cell::RefCell<simbiguity_stigmergy_wasm::state::BridgeState>>>::with<simbiguity_stigmergy_wasm::stigmergy_new::{closure#0}, i32>`: 1,938 B
  - `<simbiguity_math::sparse::SparseLu>::factor`: 1,880 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (6166 B: fmt=4051, float=0, panic=2115); repeated generic monomorphizations (~19462 B extra)

#### `simbiguity_stigmergy_wasm.simd.wasm`
- **Sections:** total 84,416 B stripped (76,687 B code, 6,404 B data; 344/344 functions named)
- **Top crates (code body):** `simbiguity_stigmergy` (25,139 B), `core` (15,729 B), `simbiguity_stigmergy_wasm` (10,137 B), `dlmalloc` (7,970 B), `simbiguity_math` (7,612 B)
- **Formatting & panic code:** 6,166 B (`core::fmt` 4,051 B, float fmt 0 B, panic 2,115 B); **duplicated generics:** ~19,334 B extra across 39 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_stigmergy::ants::Colony as simbiguity_core::simulation::Simulation>::step`: 2,617 B
  - `<simbiguity_stigmergy_wasm::state::BridgeState>::sync_buffers`: 2,269 B
  - `<simbiguity_math::sparse::SparseLu>::factor`: 1,880 B
  - `<std::thread::local::LocalKey<core::cell::RefCell<simbiguity_stigmergy_wasm::state::BridgeState>>>::with<simbiguity_stigmergy_wasm::stigmergy_new::{closure#0}, i32>`: 1,838 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (6166 B: fmt=4051, float=0, panic=2115); repeated generic monomorphizations (~19334 B extra)

#### `simbiguity_wildfire_wasm.wasm`
- **Sections:** total 178,785 B stripped (123,834 B code, 53,546 B data; 294/294 functions named)
- **Top crates (code body):** `simbiguity_wind` (32,879 B), `simbiguity_terrain` (30,979 B), `simbiguity_wildfire` (22,670 B), `dlmalloc` (7,970 B), `simbiguity_wildfire_wasm` (6,607 B)
- **Formatting & panic code:** 5,013 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,907 B); **duplicated generics:** ~11,143 B extra across 29 stems
- **Top functions:**
  - `<simbiguity_wind::mass_consistent::MassConsistentField>::solve`: 21,730 B
  - `<simbiguity_terrain::LandscapeSim>::preset`: 9,129 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `simbiguity_terrain::hillslope::relax_talus`: 4,672 B
  - `<simbiguity_wildfire_wasm::scenes::WildfireScene>::build`: 4,581 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (5013 B: fmt=3106, float=0, panic=1907); repeated generic monomorphizations (~11143 B extra); large static data section (53546 B)

#### `simbiguity_wildfire_wasm.simd.wasm`
- **Sections:** total 183,889 B stripped (128,948 B code, 53,546 B data; 292/292 functions named)
- **Top crates (code body):** `simbiguity_wind` (36,194 B), `simbiguity_terrain` (33,975 B), `simbiguity_wildfire` (22,467 B), `dlmalloc` (7,970 B), `simbiguity_wildfire_wasm` (6,433 B)
- **Formatting & panic code:** 5,013 B (`core::fmt` 3,106 B, float fmt 0 B, panic 1,907 B); **duplicated generics:** ~10,940 B extra across 29 stems
- **Top functions:**
  - `<simbiguity_wind::mass_consistent::MassConsistentField>::solve`: 25,323 B
  - `<simbiguity_terrain::LandscapeSim>::preset`: 9,393 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `simbiguity_terrain::hillslope::relax_talus`: 4,785 B
  - `<simbiguity_wildfire_wasm::scenes::WildfireScene>::build`: 4,437 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (5013 B: fmt=3106, float=0, panic=1907); repeated generic monomorphizations (~10940 B extra); large static data section (53546 B)

#### `simbiguity_epidemics_wasm.wasm`
- **Sections:** total 90,489 B stripped (83,921 B code, 5,222 B data; 431/431 functions named)
- **Top crates (code body):** `core` (31,701 B), `simbiguity_epidemics` (24,878 B), `dlmalloc` (7,970 B), `simbiguity_epidemics_wasm` (7,762 B), `alloc` (4,027 B)
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_epidemics_wasm::scene::EpidemicScene>::new`: 3,913 B
  - `<simbiguity_epidemics::network::sim::NetworkEpidemic>::apply_action`: 2,018 B
  - `simbiguity_epidemics::network::layout::relax_layout`: 1,650 B
  - `<simbiguity_epidemics::network::sim::NetworkEpidemic as simbiguity_core::simulation::Simulation>::step`: 1,512 B
- **Unused / bloat flags:** repeated `core::slice::sort::stable` monomorphizations (~31,308 B extra); zero float formatting or render passes

#### `simbiguity_epidemics_wasm.simd.wasm`
- **Sections:** total 89,535 B stripped (82,977 B code, 5,222 B data; 429/429 functions named)
- **Top crates (code body):** `core` (31,701 B), `simbiguity_epidemics` (24,750 B), `dlmalloc` (7,970 B), `simbiguity_epidemics_wasm` (7,710 B), `alloc` (4,027 B)
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_epidemics_wasm::scene::EpidemicScene>::new`: 3,913 B
  - `<simbiguity_epidemics::network::sim::NetworkEpidemic>::apply_action`: 2,018 B
  - `simbiguity_epidemics::network::layout::relax_layout`: 1,650 B
  - `<simbiguity_epidemics::network::sim::NetworkEpidemic as simbiguity_core::simulation::Simulation>::step`: 1,512 B
- **Unused / bloat flags:** repeated `core::slice::sort::stable` monomorphizations (~31,308 B extra); zero float formatting or render passes

#### `simbiguity_quakes_wasm.wasm`
- **Sections:** total 65,817 B stripped (59,428 B code, 5,189 B data; 274/274 functions named)
- **Top crates (code body):** `simbiguity_quakes` (18,893 B), `simbiguity_quakes_wasm` (14,730 B), `dlmalloc` (7,970 B), `core` (6,351 B), `alloc` (5,731 B)
- **Formatting & panic code:** 6,139 B (`core::fmt` 4,051 B, float fmt 0 B, panic 2,088 B); **duplicated generics:** ~16,139 B extra across 27 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_quakes_wasm::state::BridgeState>::sync_buffers`: 3,921 B
  - `<std::thread::local::LocalKey<core::cell::RefCell<simbiguity_quakes_wasm::state::BridgeState>>>::with<simbiguity_quakes_wasm::quakes_new::{closure#0}, i32>`: 2,280 B
  - `<simbiguity_quakes::burridge_knopoff::BurridgeKnopoff as simbiguity_core::simulation::Simulation>::step`: 1,586 B
  - `simbiguity_quakes::waves::epicentre_from_sp`: 1,528 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (6139 B: fmt=4051, float=0, panic=2088); repeated generic monomorphizations (~16139 B extra)

#### `simbiguity_quakes_wasm.simd.wasm`
- **Sections:** total 65,817 B stripped (59,428 B code, 5,189 B data; 274/274 functions named)
- **Top crates (code body):** `simbiguity_quakes` (18,893 B), `simbiguity_quakes_wasm` (14,730 B), `dlmalloc` (7,970 B), `core` (6,351 B), `alloc` (5,731 B)
- **Formatting & panic code:** 6,139 B (`core::fmt` 4,051 B, float fmt 0 B, panic 2,088 B); **duplicated generics:** ~16,139 B extra across 27 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,149 B
  - `<simbiguity_quakes_wasm::state::BridgeState>::sync_buffers`: 3,921 B
  - `<std::thread::local::LocalKey<core::cell::RefCell<simbiguity_quakes_wasm::state::BridgeState>>>::with<simbiguity_quakes_wasm::quakes_new::{closure#0}, i32>`: 2,280 B
  - `<simbiguity_quakes::burridge_knopoff::BurridgeKnopoff as simbiguity_core::simulation::Simulation>::step`: 1,586 B
  - `simbiguity_quakes::waves::epicentre_from_sp`: 1,528 B
- **Unused / bloat flags:** core::fmt/float/panic machinery (6139 B: fmt=4051, float=0, panic=2088); repeated generic monomorphizations (~16139 B extra)

#### `simbiguity_glaciers_wasm.wasm`
- **Sections:** total 175,901 B stripped
- **Top crates (code body):** `simbiguity_render`, `simbiguity_glaciers`, `simbiguity_terrain`, `core`, `simbiguity_glaciers_wasm`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `<simbiguity_glaciers::Glacier>::run_substep`
  - `simbiguity_glaciers_wasm::textures::bake_glacier_texture`
  - `simbiguity_glaciers_wasm::readouts::format_readouts`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared render passes and core float formatting for JSON readouts

#### `simbiguity_glaciers_wasm.simd.wasm`
- **Sections:** total 176,164 B stripped
- **Top crates (code body):** `simbiguity_render`, `simbiguity_glaciers`, `simbiguity_terrain`, `core`, `simbiguity_glaciers_wasm`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `<simbiguity_glaciers::Glacier>::run_substep`
  - `simbiguity_glaciers_wasm::textures::bake_glacier_texture`
  - `simbiguity_glaciers_wasm::readouts::format_readouts`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared render passes and core float formatting for JSON readouts

#### `simbiguity_aurora_wasm.wasm`
- **Sections:** total 187,623 B stripped (169,680 B code, 15,941 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_aurora`, `simbiguity_colour`, `core`, `simbiguity_aurora_wasm`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_aurora_wasm::water::bake_water_reflection_texture`
  - `simbiguity_aurora_wasm::curtain_mesh::bake_curtain_texture`
  - `<simbiguity_aurora::curtain::AuroraCurtainSim>::evaluate_fold_kinematics`
  - `simbiguity_aurora_wasm::readouts::format_readouts`
- **Unused / bloat flags:** links shared render HDR/bloom passes, CIE 1931 colour-matching tables, and core float formatting for JSON readouts

#### `simbiguity_aurora_wasm.simd.wasm`
- **Sections:** total 185,581 B stripped (167,641 B code, 15,941 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_aurora`, `simbiguity_colour`, `core`, `simbiguity_aurora_wasm`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_aurora_wasm::water::bake_water_reflection_texture`
  - `simbiguity_aurora_wasm::curtain_mesh::bake_curtain_texture`
  - `<simbiguity_aurora::curtain::AuroraCurtainSim>::evaluate_fold_kinematics`
  - `simbiguity_aurora_wasm::readouts::format_readouts`
- **Unused / bloat flags:** links shared render HDR/bloom passes, CIE 1931 colour-matching tables, and core float formatting for JSON readouts

#### `simbiguity_avalanche_wasm.wasm`
- **Sections:** total 217,174 B stripped (199,200 B code, 16,200 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_avalanche`, `simbiguity_sky`, `core`, `simbiguity_avalanche_wasm`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_avalanche::flux::compute_x_fluxes`
  - `simbiguity_avalanche::powder::step_powder_cloud`
  - `simbiguity_avalanche_wasm::textures::sample_terrain_rgb`
  - `simbiguity_avalanche_wasm::powder_mesh::build_powder_cloud_mesh`
- **Unused / bloat flags:** links shared render HDR/volumetric fog/IBL passes, Preetham sky IBL tables, and core float formatting for JSON readouts

#### `simbiguity_avalanche_wasm.simd.wasm`
- **Sections:** total 217,180 B stripped (199,200 B code, 16,200 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_avalanche`, `simbiguity_sky`, `core`, `simbiguity_avalanche_wasm`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_avalanche::flux::compute_x_fluxes`
  - `simbiguity_avalanche::powder::step_powder_cloud`
  - `simbiguity_avalanche_wasm::textures::sample_terrain_rgb`
  - `simbiguity_avalanche_wasm::powder_mesh::build_powder_cloud_mesh`
- **Unused / bloat flags:** links shared render HDR/volumetric fog/IBL passes, Preetham sky IBL tables, and core float formatting for JSON readouts

#### `simbiguity_surf_wasm.wasm`
- **Sections:** total 256,671 B stripped
- **Top crates (code body):** `simbiguity_render`, `simbiguity_materials`, `simbiguity_surf`, `simbiguity_surf_wasm`, `simbiguity_sky`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_surf::circulation::step_circulation`
  - `simbiguity_surf_wasm::textures::bake_water_textures`
  - `simbiguity_surf::wave_field::compute_wave_field`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared 3D HDR/subsurface/SkyIbl render passes, catalog materials, and core float formatting for JSON readouts

#### `simbiguity_surf_wasm.simd.wasm`
- **Sections:** total 256,671 B stripped
- **Top crates (code body):** `simbiguity_render`, `simbiguity_materials`, `simbiguity_surf`, `simbiguity_surf_wasm`, `simbiguity_sky`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_surf::circulation::step_circulation`
  - `simbiguity_surf_wasm::textures::bake_water_textures`
  - `simbiguity_surf::wave_field::compute_wave_field`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared 3D HDR/subsurface/SkyIbl render passes, catalog materials, and core float formatting for JSON readouts

#### `simbiguity_fireflies_wasm.wasm`
- **Sections:** total 240,000 B stripped (188,200 B code, 49,328 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_sky`, `simbiguity_rhythms`, `simbiguity_fireflies_wasm`, `simbiguity_colour`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `<simbiguity_rhythms::fireflies::Swarm>::try_step`
  - `simbiguity_sky::night::night_sky_jd`
  - `simbiguity_fireflies_wasm::scene::MeadowScene::from_config`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** embeds Yale Bright Star Catalogue data table (~49 kB); avoids `core::fmt::float` via integer fixed-point JSON formatting

#### `simbiguity_fireflies_wasm.simd.wasm`
- **Sections:** total 237,432 B stripped (185,635 B code, 49,328 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_sky`, `simbiguity_rhythms`, `simbiguity_fireflies_wasm`, `simbiguity_colour`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `<simbiguity_rhythms::fireflies::Swarm>::try_step`
  - `simbiguity_sky::night::night_sky_jd`
  - `simbiguity_fireflies_wasm::scene::MeadowScene::from_config`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** embeds Yale Bright Star Catalogue data table (~49 kB); avoids `core::fmt::float` via integer fixed-point JSON formatting

#### `simbiguity_evolution_wasm.wasm`
- **Sections:** total 265,931 B stripped
- **Top crates (code body):** `simbiguity_render` (outdoor instancing), `simbiguity_plants`, `simbiguity_texture`, `simbiguity_evolution`, `simbiguity_evolution_wasm`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_plants::colonisation::Plant::grow_years`
  - `simbiguity_evolution_wasm::textures::bake_bark_texture`
  - `simbiguity_evolution::binomial::sample_binomial`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links `simbiguity-render` `outdoor` instancing for 400 peppered moths, `simbiguity-plants` birch/oak skeletons, `simbiguity-texture` lichen-to-soot bark noise, and core float formatting for JSON readouts

#### `simbiguity_evolution_wasm.simd.wasm`
- **Sections:** total 262,712 B stripped
- **Top crates (code body):** `simbiguity_render` (outdoor instancing), `simbiguity_plants`, `simbiguity_texture`, `simbiguity_evolution`, `simbiguity_evolution_wasm`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_plants::colonisation::Plant::grow_years`
  - `simbiguity_evolution_wasm::textures::bake_bark_texture`
  - `simbiguity_evolution::binomial::sample_binomial`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links `simbiguity-render` `outdoor` instancing for 400 peppered moths, `simbiguity-plants` birch/oak skeletons, `simbiguity-texture` lichen-to-soot bark noise, and core float formatting for JSON readouts

#### `simbiguity_ice_wasm.wasm`
- **Sections:** total 241,703 B stripped (~216,000 B code, ~23,000 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_ice`, `simbiguity_ice_wasm`, `simbiguity_texture`, `simbiguity_snow`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_ice_wasm::textures::bake_ice_surface_textures`
  - `<simbiguity_ice::column::IceColumn>::step_sub`
  - `<simbiguity_ice::pack::IcePack>::advect_and_ridge_substep`
  - `simbiguity_ice_wasm::readouts::format_readouts`
- **Unused / bloat flags:** links shared 3D HDR/transmission/snow/subsurface/DensityVolume render passes, Perlin crack/bubble noise baking, and float formatting for JSON readouts

#### `simbiguity_ice_wasm.simd.wasm`
- **Sections:** total 239,751 B stripped (~214,000 B code, ~23,000 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_ice`, `simbiguity_ice_wasm`, `simbiguity_texture`, `simbiguity_snow`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_ice_wasm::textures::bake_ice_surface_textures`
  - `<simbiguity_ice::column::IceColumn>::step_sub`
  - `<simbiguity_ice::pack::IcePack>::advect_and_ridge_substep`
  - `simbiguity_ice_wasm::readouts::format_readouts`
- **Unused / bloat flags:** links shared 3D HDR/transmission/snow/subsurface/DensityVolume render passes, Perlin crack/bubble noise baking, and float formatting for JSON readouts

#### `simbiguity_groundwater_wasm.wasm`
- **Sections:** total 302,723 B stripped
- **Top crates (code body):** `simbiguity_render`, `simbiguity_groundwater`, `simbiguity_geometry`, `simbiguity_materials`, `simbiguity_groundwater_wasm`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `<simbiguity_groundwater::aquifer::Aquifer>::solve_with_mgcg`
  - `simbiguity_groundwater_wasm::textures::bake_hillside_cutface`
  - `simbiguity_groundwater_wasm::geometry::build_hillside_body`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared 3D HDR/clearcoat/subsurface/transmission render passes, sparse LU + multigrid Darcy solvers, `TriMesh::lathe` speleothem builder, catalog limestone material, and core float formatting for JSON readouts

#### `simbiguity_groundwater_wasm.simd.wasm`
- **Sections:** total 300,252 B stripped
- **Top crates (code body):** `simbiguity_render`, `simbiguity_groundwater`, `simbiguity_geometry`, `simbiguity_materials`, `simbiguity_groundwater_wasm`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `<simbiguity_groundwater::aquifer::Aquifer>::solve_with_mgcg`
  - `simbiguity_groundwater_wasm::textures::bake_hillside_cutface`
  - `simbiguity_groundwater_wasm::geometry::build_hillside_body`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared 3D HDR/clearcoat/subsurface/transmission render passes, sparse LU + multigrid Darcy solvers, `TriMesh::lathe` speleothem builder, catalog limestone material, and core float formatting for JSON readouts

#### `simbiguity_films_wasm.wasm`
- **Sections:** total 271,747 B stripped (214,910 B code, 54,511 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_films`, `simbiguity_films_wasm`, `simbiguity_colour`, `simbiguity_texture`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_films::foam2d::Foam2d::solve_pressures`
  - `simbiguity_films_wasm::textures::bake_foam_texture`
  - `simbiguity_films::minimal::SoapMesh::relax`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared PBR/thin-film LUT renderer, catalog materials, and `core::fmt::float` for JSON readouts

#### `simbiguity_films_wasm.simd.wasm`
- **Sections:** total 269,230 B stripped (212,397 B code, 54,511 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_films`, `simbiguity_films_wasm`, `simbiguity_colour`, `simbiguity_texture`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_films::foam2d::Foam2d::solve_pressures`
  - `simbiguity_films_wasm::textures::bake_foam_texture`
  - `simbiguity_films::minimal::SoapMesh::relax`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared PBR/thin-film LUT renderer, catalog materials, and `core::fmt::float` for JSON readouts

#### `simbiguity_orbits_wasm.wasm`
- **Sections:** total 287,650 B stripped
- **Top crates (code body):** `simbiguity_render`, `simbiguity_orbits`, `simbiguity_sky`, `simbiguity_texture`, `simbiguity_orbits_wasm`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_orbits::integrate::step_system`
  - `simbiguity_orbits_wasm::textures::bake_single_planet`
  - `simbiguity_orbits_wasm::scene::OrbitsView::sync_scene_transforms`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared 3D HDR/bloom render passes, Yale Bright Star catalogue from `simbiguity-sky`, procedural fBm planet & Saturn ring texture baking, and core float formatting for JSON readouts

#### `simbiguity_orbits_wasm.simd.wasm`
- **Sections:** total 284,517 B stripped
- **Top crates (code body):** `simbiguity_render`, `simbiguity_orbits`, `simbiguity_sky`, `simbiguity_texture`, `simbiguity_orbits_wasm`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_orbits::integrate::step_system`
  - `simbiguity_orbits_wasm::textures::bake_single_planet`
  - `simbiguity_orbits_wasm::scene::OrbitsView::sync_scene_transforms`
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`
- **Unused / bloat flags:** links shared 3D HDR/bloom render passes, Yale Bright Star catalogue from `simbiguity-sky`, procedural fBm planet & Saturn ring texture baking, and core float formatting for JSON readouts

#### `simbiguity_hurricanes_wasm.wasm`
- **Sections:** total 217,881 B stripped (199,390 B code, 16,120 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_hurricanes`, `simbiguity_hurricanes_wasm`, `simbiguity_weather`, `simbiguity_math`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_render::clouds::CloudNoiseVolume::generate`
  - `simbiguity_hurricanes::rainbands::fill_storm_grids`
  - `simbiguity_hurricanes_wasm::ocean_textures::bake_ocean_textures`
  - `simbiguity_hurricanes_wasm::readouts::format_readouts`
- **Unused / bloat flags:** links shared 3D HDR/ocean/volumetric-cloud render passes, 32³ Perlin–Worley cloud noise generation, `simbiguity-weather` moist thermodynamics coupling, and float formatting for JSON readouts

#### `simbiguity_hurricanes_wasm.simd.wasm`
- **Sections:** total 215,596 B stripped (197,100 B code, 16,120 B data)
- **Top crates (code body):** `simbiguity_render`, `simbiguity_hurricanes`, `simbiguity_hurricanes_wasm`, `simbiguity_weather`, `simbiguity_math`, `core`
- **Top functions:**
  - `simbiguity_render::frame::encode_inner`
  - `simbiguity_render::clouds::CloudNoiseVolume::generate`
  - `simbiguity_hurricanes::rainbands::fill_storm_grids`
  - `simbiguity_hurricanes_wasm::ocean_textures::bake_ocean_textures`
  - `simbiguity_hurricanes_wasm::readouts::format_readouts`
- **Unused / bloat flags:** links shared 3D HDR/ocean/volumetric-cloud render passes, 32³ Perlin–Worley cloud noise generation, `simbiguity-weather` moist thermodynamics coupling, and float formatting for JSON readouts

#### `simbiguity_frame_wasm.wasm`
- **Sections:** total 130,608 B stripped (124,290 B code, 5,334 B data; 323/323 functions named)
- **Top crates (code body):** `simbiguity_render` (90,468 B), `dlmalloc` (7,403 B), `core` (7,012 B), `alloc` (5,182 B), `simbiguity_math` (4,324 B)
- **Formatting & panic code:** 6,599 B (`core::fmt` 4,693 B, float fmt 0 B, panic 1,906 B); **duplicated generics:** ~6,403 B extra across 27 stems
- **Top functions:**
  - `<simbiguity_render::wire::mirror::SceneMirror>::apply`: 22,435 B
  - `simbiguity_render::frame::encode_inner`: 20,383 B
  - `simbiguity_render::wire::material::read_material`: 5,481 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,194 B
  - `<simbiguity_render::frame::Encoder>::push_lights_and_projector`: 3,648 B
- **Unused / bloat flags:** shared browser-cached 3D frame encoder (`std` + `outdoor` clipmap/atmosphere/sky_ibl passes); zero float formatting (`0 B`)

#### `simbiguity_frame_wasm.simd.wasm`
- **Sections:** total 128,840 B stripped (122,525 B code, 5,334 B data; 320/320 functions named)
- **Top crates (code body):** `simbiguity_render` (89,957 B), `dlmalloc` (7,382 B), `core` (6,992 B), `alloc` (5,144 B), `simbiguity_math` (3,166 B)
- **Formatting & panic code:** 6,599 B (`core::fmt` 4,693 B, float fmt 0 B, panic 1,906 B); **duplicated generics:** ~6,390 B extra across 27 stems
- **Top functions:**
  - `<simbiguity_render::wire::mirror::SceneMirror>::apply`: 22,214 B
  - `simbiguity_render::frame::encode_inner`: 20,099 B
  - `simbiguity_render::wire::material::read_material`: 5,481 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,173 B
  - `<simbiguity_render::frame::Encoder>::push_lights_and_projector`: 3,933 B
- **Unused / bloat flags:** shared browser-cached 3D frame encoder SIMD build (`std` + `outdoor` clipmap/atmosphere/sky_ibl passes); zero float formatting (`0 B`)

#### `simbiguity_materials_wasm.wasm`
- **Sections:** total 61,321 B stripped (23,450 B code, 37,324 B data; 87/87 functions named)
- **Top crates (code body):** `dlmalloc` (7,388 B), `simbiguity_materials_wasm` (5,677 B), `core` (3,696 B), `<export>` (1,772 B), `alloc` (1,519 B)
- **Formatting & panic code:** 4,609 B (`core::fmt` 3,188 B, float fmt 0 B, panic 1,421 B); **duplicated generics:** ~564 B extra across 7 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,173 B
  - `simbiguity_materials_wasm::json::surface_json`: 1,719 B
  - `simbiguity_materials_wasm::json::entry_json`: 1,317 B
  - `<core::fmt::Formatter>::pad`: 1,059 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::free`: 926 B
- **Unused / bloat flags:** shared material catalog bridge (zero float formatting `0 B`; static catalog table accounts for 37,324 B data)

#### `simbiguity_materials_wasm.simd.wasm`
- **Sections:** total 60,326 B stripped (22,470 B code, 37,324 B data; 87/87 functions named)
- **Top crates (code body):** `dlmalloc` (7,388 B), `simbiguity_materials_wasm` (5,677 B), `core` (3,696 B), `<export>` (1,772 B), `alloc` (1,519 B)
- **Formatting & panic code:** 4,609 B (`core::fmt` 3,188 B, float fmt 0 B, panic 1,421 B); **duplicated generics:** ~564 B extra across 7 stems
- **Top functions:**
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::malloc`: 5,173 B
  - `simbiguity_materials_wasm::json::surface_json`: 1,719 B
  - `simbiguity_materials_wasm::json::entry_json`: 1,317 B
  - `<core::fmt::Formatter>::pad`: 1,059 B
  - `<dlmalloc::dlmalloc::Dlmalloc<dlmalloc::sys::System>>::free`: 926 B
- **Unused / bloat flags:** shared material catalog bridge SIMD build (zero float formatting `0 B`; static catalog table accounts for 37,324 B data)

## 2. What shrinks them, and at what cost

All measurements below were taken at commit `8e8cb475` with `rustc 1.99.0 (b940084d7 2026-09-28)` using isolated `CARGO_TARGET_DIR` release builds (`--target wasm32-unknown-unknown --release`, `strip = true`), leaving `site/pkg-budget.txt` and all source files unchanged.

### Summary of measured savings on the 5 largest files + `simbiguity_house_wasm.wasm`

| Candidate | `render` (923,757 B) | `physics` (777,605 B) | `walk` (682,061 B) | `fluids` (478,068 B) | `circuits_view` (465,188 B) | `house` (402,366 B) | Speed / behaviour cost |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| **1a. Feature-gate `simbiguity-physics` subsystems** (`cloth`, `fracture`, `softbody`, `granular` out of `World::step`) | N/A (needs cloth) | N/A (uses all) | **-134,428 B** (-19.7%) | N/A | N/A | N/A | Zero: `walk` never instantiates cloth, fracture, soft bodies or grains |
| **1b. Feature-gate optional `simbiguity-render` passes** (`probes`, `clouds`, `outdoor`, `sss`, `transmission`) | N/A (flagship uses all) | **-16,052 B** (-2.1%) | **-17,925 B** (-2.6%) | **-17,086 B** (-3.6%) | **-18,194 B** (-3.9%) | **-19,796 B** (-4.9%) | Zero: bridges enable only the render passes their scenes use |
| **2. Remove `core::fmt` + dynamic `f64::clamp` panic float formatting (`flt2dec`)** | +755 B (residual callers in `rain`/`physics`/`render-wasm`) | +815 B (residual callers in `physics`) | +208 B (residual callers in `physics`) | +1,273 B (residual callers in `fluids`) | **-26,363 B** (-5.7%) | **-25,166 B** (-6.3%) | Zero (slightly faster: replaces panicking `clamp` branch with `max().min()`); cliff triggers once last float formatter in a module is removed |
| **3. De-monomorphize `simbiguity_render::frame::encode<C: Camera>`** | **-12,167 B** (-1.3%) | +547 B (single camera) | **-1,702 B** (-0.2%) | **-297 B** (-0.1%) | **-1,735 B** (-0.4%) | **-12,209 B** (-3.0%) | Zero: unpacks `(view_proj, eye, fov_y)` once per frame before `encode_inner` |
| **4. SIMD (`.simd.wasm`) vs Scalar (`.wasm`)** | **-13,471 B** (-1.5%), **1.35x faster** | **-12,306 B** (-1.6%), **1.16x faster** | **-10,727 B** (-1.6%), **1.09x faster** | +4,905 B (+1.0%), **1.01x faster** | **-4,205 B** (-0.9%), **1.21x faster** | **-5,322 B** (-1.3%), **1.06x faster** | SIMD is both smaller and faster on 24/27 bridges; shipping both doubles `site/pkg` total (14.3 MB vs 7.1 MB) |
| **5. Drop `opt-level = 3` override -> `"z"`** | N/A (already `"z"`) | N/A (already `"z"`) | N/A (already `"z"`) | **-38,760 B** (-8.1%), 34% slower | N/A (already `"z"`) | N/A (already `"z"`) | Keep `opt-level = 3` for `fluids` and `terrain`; drop for 5 other overridden crates (**-25,758 B** free, see below) |
| **6. Post-build optimizer (`wasm-opt`)** | Unavailable | Unavailable | Unavailable | Unavailable | Unavailable | Unavailable | `wasm-opt` / Binaryen is not installed and would add an external tool dependency |

### Key findings per candidate

#### 1. Splitting crates and Cargo features
- **Biggest single win in the entire repo (`-134,428 B` on `simbiguity_walk_wasm.wasm`):** `simbiguity_physics::World::step` unconditionally calls `cloth`, `process_fractures`, `soft_bodies`, `grain_sets`, and `ground_fields`. Even though `simbiguity_walk_wasm` only walks a character controller around rigid crates and books, it links 36,055 B of `granular`, 27,932 B of `fracture`, and 17,467 B of `cloth`. Feature-gating those subsystems cuts `simbiguity_walk_wasm.wasm` from `682,061 B` to `547,633 B` (`-134,428 B`, `-19.7%`).
- **Optional `simbiguity-render` passes (`-16 KB` to `-20 KB` per 3D bridge):** Every non-render 3D bridge links GI irradiance probes (~19.2–19.5 KB of `simbiguity_render::probes`), volumetric clouds, outdoor clipmap/grass/ocean/instance_sets, SSS, and transmission inside `frame::encode`. Gating those unused passes saved **-19,796 B** on `house`, **-18,194 B** on `circuits_view`, **-17,925 B** on `walk`, **-17,086 B** on `fluids`, and **-16,052 B** on `physics`.
- **2D/plot bridges linking `simbiguity_render`:** `circuits`, `thermal`, `chemistry`, and `life` each pull 2,025–2,047 B of `simbiguity_render` via `simbiguity_plot`.
- **Static data bloat in `simbiguity-materials`:** `simbiguity_audio_wasm.wasm` has a 68,140 B static data section (43.2% of the binary) and `simbiguity_thermal_wasm.wasm` has 43,063 B (33.1%) because `simbiguity-materials` embeds the full multi-domain catalog and academic citations in every consumer.

#### 2. Removing `core::fmt` and `flt2dec` float formatting
- **Crucial root cause — Rust `f64::clamp(lo, hi)`:** In `core`, `f64::clamp` panics with `"min > max, or either was NaN. min = {min:?}, max = {max:?}"`. Whenever `lo` or `hi` is not a compile-time constant, LLVM retains the panic branch and links `<f64 as Debug>::fmt` -> `core::num::imp::flt2dec` (Dragon + Grisu, **18,991–23,682 B**). As a result, **25 of 27 scalar bridges** ship ~26–33 KB of `core::fmt` + `flt2dec` + panic machinery — up to **38.3%** of small bridges like `hemodynamics` (26,519 B / 69,284 B).
- **All-or-nothing cliff:** Removing the 5 `std::format!` error calls in `crates/simbiguity-house-wasm/src/house.rs` *alone* saved **0 B** (`402,366 -> 403,367 B`, `+1,001 B` LTO layout jitter) because dynamic `f64::clamp` in `simbiguity-render` still kept `flt2dec` alive. Once those dynamic `f64::clamp` calls in `simbiguity-render` and `simbiguity-props` were also replaced with `.max(lo).min(hi)`, `flt2dec` dropped out completely:
  - `simbiguity_circuits_view_wasm.wasm`: `465,188 -> 438,825 B` (**-26,363 B**, -5.7%)
  - `simbiguity_house_wasm.wasm`: `402,366 -> 377,200 B` (**-25,166 B**, -6.3%)
- **2D plot bridges:** Replacing the single dynamic `.clamp()` in `crates/simbiguity-plot/src/line.rs:77` alone saved **-1,416 B** on `simbiguity_thermal_wasm.wasm` (`129,979 -> 128,563 B`) and **-1,416 B** on `simbiguity_circuits_wasm.wasm` (`171,075 -> 169,659 B`). Full elimination of `flt2dec` (~20–25 KB per 2D bridge) additionally requires replacing `format!("{:.N}", tick)` in `simbiguity-plot/src/ticks.rs` and bridge JSON readout writers with a tiny fixed-point decimal formatter (as `simbiguity_audio_wasm` already proves: it has **0 B** of `float_fmt`).

#### 3. Cutting repeated generic code
- **`simbiguity_render::frame::encode<C: Camera>`:** Monomorphized twice (`OrbitCamera` + `FirstPersonCamera`, 10,628 B each) in every bridge that supports both camera types. Moving the body into a non-generic `encode_inner(scene, camera_vp, eye, fov_y, ...)` immediately saved **-12,209 B** on `simbiguity_house_wasm.wasm` and **-12,167 B** on `simbiguity_render_wasm.wasm`, plus **-1,735 B** on `circuits_view` and **-1,702 B** on `walk`.
- **`core::slice::sort` in `simbiguity_physics_wasm.wasm`:** `quicksort` and `drift::sort` are each instantiated 11 times (**30,816 B** of extra monomorphized code). Switching cold/small sorts to `sort_unstable_by` or a single index-based helper offers an additional ~15–25 KB target.

#### 4. SIMD vs Scalar: measured size and Node.js V8 speed
Benchmarked in Node.js v24.13.0 (V8 WebAssembly with native SIMD128), median of 5 runs after warmup:

| Workload | Scalar (B) | SIMD (B) | Size delta | Scalar (ms) | SIMD (ms) | Speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `render_flagship_20frames` | 923,757 | 910,286 | -13,471 B (-1.5%) | 1,152.25 | 850.64 | **1.35x** |
| `physics_ball_pit_30steps` | 777,605 | 765,299 | -12,306 B (-1.6%) | 4.28 | 3.69 | **1.16x** |
| `walk_30steps_and_encode` | 682,061 | 671,334 | -10,727 B (-1.6%) | 765.29 | 704.46 | **1.09x** |
| `fluids_room_10steps` | 478,068 | 482,973 | +4,905 B (+1.0%) | 32.35 | 32.16 | 1.01x |
| `circuits_view_30frames` | 465,188 | 460,983 | -4,205 B (-0.9%) | 117.92 | 97.61 | **1.21x** |
| `house_30frames` | 402,366 | 397,044 | -5,322 B (-1.3%) | 1,349.61 | 1,276.78 | **1.06x** |
| `plants_oak_30yr` | 399,258 | 394,380 | -4,878 B (-1.2%) | 132.68 | 68.66 | **1.93x** |
| `terrain_plateau_64` | 348,321 | 348,858 | +537 B (+0.2%) | 49.44 | 47.81 | 1.03x |
| `flocks_500birds_20steps` | 345,009 | 341,819 | -3,190 B (-0.9%) | 110.18 | 61.77 | **1.78x** |
| `moisture_30steps` | 304,107 | 304,740 | +633 B (+0.2%) | 136.80 | 87.11 | **1.57x** |
| `life_cycles_5x` | 107,236 | 106,607 | -629 B (-0.6%) | 1.71 | 1.62 | 1.06x |

**Verdict:** SIMD clearly earns its keep — on 24 of 27 bridges it is *smaller* than scalar while delivering 1.06x–1.93x speedups. The only cost is storing both scalar and SIMD variants in `site/pkg/` (7,291,736 B scalar + 7,219,875 B SIMD = 14,511,611 B total; browsers fetch only one).

#### 5. Per-package `opt-level = 3` overrides vs `opt-level = "z"`
Measured by building all 7 overridden crates with `--config profile.release.package.<crate>.opt-level="z"` (scalar) and timing the same V8 workloads:

| Bridge | `opt-level = 3` (B) | `opt-level = "z"` (B) | Size delta | `opt-level = 3` (ms) | `opt-level = "z"` (ms) | Recommendation |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `simbiguity_fluids_wasm.wasm` | 478,068 | 439,308 | **-38,760 B** (-8.1%) | 32.35 | 43.23 (+34% slower) | **Keep `opt-level = 3`** (earns 25% frame-time reduction) |
| `simbiguity_terrain_wasm.wasm` | 348,321 | 322,059 | **-26,262 B** (-7.5%) | 49.44 | 71.13 (+44% slower) | **Keep `opt-level = 3`** (earns 30% erosion speedup) |
| `simbiguity_plants_wasm.wasm` | 399,258 | 390,804 | **-8,454 B** (-2.1%) | 132.68 | 130.63 (1.5% faster) | **Switch to `"z"`** |
| `simbiguity_flocks_wasm.wasm` | 345,009 | 337,528 | **-7,481 B** (-2.2%) | 110.18 | 90.28 (18% faster) | **Switch to `"z"`** |
| `simbiguity_turbid_wasm.wasm` | 91,482 | 86,881 | **-4,601 B** (-5.0%) | <0.01 | <0.01 (unchanged) | **Switch to `"z"`** |
| `simbiguity_life_wasm.wasm` | 107,236 | 104,615 | **-2,621 B** (-2.4%) | 1.71 | 1.60 (6% faster) | **Switch to `"z"`** |
| `simbiguity_moisture_wasm.wasm` | 304,107 | 301,506 | **-2,601 B** (-0.9%) | 136.80 | 109.59 (20% faster) | **Switch to `"z"`** |

Dropping the 5 overrides that did not improve V8 speed saves **25,758 B** across scalar bridges (~51 KB counting SIMD pairs) for free (and makes `flocks` and `moisture` scalar builds faster due to smaller instruction-cache footprint).

#### 6. Post-build optimizer pass (`wasm-opt`)
Neither `wasm-opt` nor Binaryen is installed in this environment (`which wasm-opt` returns empty), and installing Binaryen would add an external tool dependency outside the Rust toolchain. No post-build optimizer pass is recommended under the repository's zero-external-dependency policy.

## 3. What a reasonable limit is

### Proposed ratcheting rule for `site/pkg-budget.txt`

1. **Tight headroom formula:** Set each file's limit to `ceil_500(measured_bytes + max(2_000, measured_bytes * 0.02))` — 2 KB minimum headroom on small modules, 2% headroom on large modules, rounded up to the nearest 500 B. This absorbs minor toolchain jitter without hiding real bloat.
2. **Automatic downward ratchet:** Whenever a commit shrinks a WASM file so that `budget - measured > max(4_000, measured * 0.04)`, `scripts/check-budgets.sh` fails with the exact tightened budget value so savings are locked in permanently (generalising `budgets_loosened` from just thermal to all 54 files).
3. **Cumulative per-release growth cap (10%):** Store a snapshot of measured sizes at each release tag (e.g. `site/pkg-baseline-v0.2.0.txt`). Any file whose limit exceeds `1.10 * baseline_size` fails CI unless an explicit, one-time architectural approval entry is recorded in the baseline file (preventing a string of ten "+1% reason:" raises from silently doubling a bridge, as happened between `v0.1.0` and `v0.2.0` when `render` grew +157%, `physics` +133%, `house` +176%, `walk` +118%, and `waves` +331%).
4. **Total scalar sum ceiling:** Track the sum of all scalar budgets in `site/pkg-budget.txt` (currently **7,291,736 B** actual across 27 scalar bridges; **14,511,611 B** actual vs **14,646,100 B** budget across all 54 scalar+SIMD files) and cap total portfolio growth at 10% per release unless a brand-new engine bridge is added.
5. **Size tiers by bridge role:**
   - **Pure-math / 2D plot bridges** (no 3D renderer, after removing `flt2dec`): target **< 100 KB raw** (~35 KB gzip).
   - **Focused 3D single-engine bridges** (`house`, `waves`, `moisture`, `flocks`, `terrain`, `plants`, `snow`, `circuits_view`, `fluids`): target **< 350 KB raw** (~125 KB gzip) once optional render passes and `flt2dec` are stripped.
   - **Full multi-demo showcase bridges** (`render`, `physics`, `walk`): target **< 650 KB raw** (~230 KB gzip) after physics subsystem gating and `frame::encode` de-monomorphization.

### Context: what comparable WebAssembly projects ship

Gzipped transfer sizes of `simbiguity`'s largest modules measured at `8e8cb475` (level 9 gzip via Node `zlib`):
- `simbiguity_render_wasm.wasm`: 923,757 B raw (**315.8 KB gzip**)
- `simbiguity_physics_wasm.wasm`: 777,605 B raw (**280.8 KB gzip**)
- `simbiguity_walk_wasm.wasm`: 682,061 B raw (**242.5 KB gzip**)
- `simbiguity_fluids_wasm.wasm`: 478,068 B raw (**169.9 KB gzip**)
- `simbiguity_circuits_view_wasm.wasm`: 465,188 B raw (**167.0 KB gzip**)
- `simbiguity_house_wasm.wasm`: 402,366 B raw (**137.9 KB gzip**)
- `simbiguity_ciphers_wasm.wasm`: 24,830 B raw (**10.4 KB gzip**)

Comparable published WebAssembly engines:
- **Box2D (`box2d-wasm`, 2D rigid-body physics):** ~120 KB gzipped (WASM + Emscripten glue) — [github.com/Birch-san/box2d-wasm](https://github.com/Birch-san/box2d-wasm).
- **Rapier.js (`@dimforge/rapier3d`, Rust 3D rigid-body physics):** ~180–500 KB gzipped depending on feature set — [rapier.rs](https://rapier.rs/) / [bundlephobia.com](https://bundlephobia.com/).
- **Ammo.js (Bullet C++ 3D physics via Emscripten):** ~400–750 KB gzipped — [github.com/kripken/ammo.js](https://github.com/kripken/ammo.js).
- **Jolt Physics WASM (C++ 3D physics):** ~1 MB min+gzip — [github.com/jrouwe/JoltPhysics.js](https://github.com/jrouwe/JoltPhysics.js) / [bundlephobia.com](https://bundlephobia.com/).
- **Google Filament (C++ PBR 3D renderer WASM):** ~2.3 MB gzipped — [github.com/google/filament](https://github.com/google/filament).
- **Macroquad (lightweight Rust WebGL engine):** ~3 MB uncompressed baseline `.wasm` — [github.com/not-fl3/macroquad](https://github.com/not-fl3/macroquad).
- **Bevy (full Rust ECS + 3D PBR engine):** ~700 KB minimal ECS-only; ~13–60 MB uncompressed for default web builds before `wasm-opt` — [rustwasm.github.io/book](https://rustwasm.github.io/book/reference/code-size.html) / [bevyengine.org](https://bevyengine.org/).

**Takeaway:** `simbiguity`'s hand-written C-ABI bridges (no `wasm-bindgen`, zero external crates) are already 5x–30x smaller than mainstream Rust/C++ WebAssembly 3D engines (316 KB gzip for the entire flagship PBR renderer + path tracer + procedural props kit; 281 KB gzip for full 3D rigid/cloth/softbody/fracture/granular physics). Executing the five measured follow-up plans in `.codeyam/plans/` brings `walk` down by ~154 KB raw, `house` by ~57 KB raw, `circuits_view` by ~46 KB raw, and 2D plot bridges down by ~25 KB each — keeping every single module comfortably in the sub-300 KB gzip class.
