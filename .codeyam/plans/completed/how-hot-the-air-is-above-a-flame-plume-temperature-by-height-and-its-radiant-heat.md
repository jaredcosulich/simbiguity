---
title: "How hot the air is above a flame: plume temperature by height, and its radiant heat"
mode: backend
createdAt: "2026-12-07T21:40:18Z"
source: manual
---

## Summary

A flame warms what is held above it and beside it, and simbiguity should say by how much. `Flame` already gives its heat output, its light, and how fast its plume rises (`Flame::plume_speed`, from Heskestad's plume law), but not how hot that rising air is. This plan adds the plume's centreline temperature by height above the flame and the radiant heat reaching a nearby surface, so a program can pass both to the thermal engine. The first consumer is the House of Ambiguity's blank letter: a lemon-juice message revealed by warming the paper. Measured in simbiguity v0.1.0, the brass lamp can't do it: at most 1.894 W, and paper pressed against the glass only reaches 50–125 °C. The honest method is a candle. For a paraffin candle the model gives air about 700 K above room temperature 5 cm over the wick, about 190 K at 10 cm and about 57 K at 20 cm, with about 190 W/m² of radiation at 10 cm. Any scene with a candle, lamp flame or fire under something (a kettle, a hand, a sheet of paper) benefits too.

## Key Decisions

- **Heskestad's far-field centreline relation, as written.** `ΔT₀ = 9.1 · (T∞ / (g · c_p² · ρ∞²))^⅓ · Q_c^⅔ · (z − z₀)^(−5/3)`, with `Q_c` in kW and `c_p` in kJ/(kg·K). It uses the same convected heat as `buoyancy_flux`: `CONVECTIVE_FRACTION` × `heat_output`. Computed in closed form with `simbiguity-math`'s `powf`, with no iteration.
- **Heights are measured from the fuel surface (the wick), with Heskestad's virtual origin.** `z₀ = 0.083 · Q^⅖ − 1.02 · D` (Q in kW, D the fuel's `flame_diameter`). For a paraffin candle, z₀ ≈ 7.3 mm.
- **Inside the visible flame, the excess is capped, not infinite.** The cap is McCaffrey's measured excess on the centreline of the continuous flame, about 800 K (NBSIR 79-1910), stored as a cited constant. It applies wherever the far-field value would exceed it, which also covers any height at or below z₀. The fuel's `colour_temperature` (1900 K for a candle) is *not* used as the cap: it is the colour of glowing soot, not the temperature of the gas, and the doc comment says so. The flame already has a height (`Fuel::flame_height` × setting, reported as the state's `tip`), so no Heskestad flame-height formula is added.
- **The ambient temperature is a parameter.** Air density follows the ideal gas law from `AIR_DENSITY` at `ROOM_KELVIN`, so a warm room gives a slightly hotter plume. The specific heat stays `AIR_SPECIFIC_HEAT`.
- **API:**
  - `Flame::plume_excess_temperature(height, ambient_kelvin) -> Result<f64, ChemistryError>`
  - `Flame::plume_temperature(height, ambient_kelvin)`, the absolute temperature
  - `Flame::radiant_flux(distance) -> Result<f64, ChemistryError>`

  An unlit flame returns zero excess and zero flux, as `plume_speed` does. A negative or non-finite height or distance, or a non-positive or non-finite ambient temperature, returns `ChemistryError::InvalidParameter`.
- **Radiation from a point source.** `q″ = χ_r · Q / (4π r²)`, with `χ_r = 1 − CONVECTIVE_FRACTION`. `Flame` does not expose radiant flux today. The doc states that the point-source model holds only beyond about one flame length (4 cm for a candle), and that nearer surfaces get an overestimate.
- **Stated simplifications** (in the module docs and the model card):
  - The correlations come from fires tens of centimetres to metres across. At candle scale the shape is right and the absolute numbers are approximate (expect tens of percent).
  - The plume is steady and axisymmetric in still air.
  - Only the centreline is given. Off-axis the temperature falls off roughly like a Gaussian, which is a possible follow-up.
  - Draughts are not coupled, though `air_speed` exists for a later plan.
- **Additive only, so it is a patch release.** It goes in the CHANGELOG's Unreleased **Added** section and ships in the next patch tag, which can be the same 0.1.1 as the filament-light plan. The house then moves its pin to that tag.

## Implementation

### 1. Plume temperature and radiant flux

**File**: `crates/simbiguity-chemistry/src/flames.rs`

- Add the McCaffrey cap and Heskestad's 9.1 coefficient as cited constants, and a virtual-origin helper.
- Add `plume_excess_temperature`, `plume_temperature` and `radiant_flux` next to `plume_speed`.
- Add a line about the plume's temperature to the module docs' "Smoke and a plume" bullet.
- Tests go in the module's existing `mod tests`.

### 2. Show it

**File**: `crates/simbiguity-chemistry-wasm/src/flame_readouts.rs`

Beside the existing plume-speed readout at 0.5 m, add plume temperature readouts at 10 cm and 20 cm and the radiant flux at 10 cm. If that changes the bridge's exported API, update `site/docs/browser-api.md` as well, which the xtask bridge API test checks.

### 3. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

- An Unreleased **Added** entry.
- A model card entry for flame plumes in the capabilities registry, whose `proves` names the new tests. The registry has no flames entry yet, so this adds one, with its stated simplifications and sources.

## Reused existing code

- `Flame::plume_speed`, `Flame::buoyancy_flux`, `CONVECTIVE_FRACTION`, `AIR_DENSITY` and `AIR_SPECIFIC_HEAT` in `crates/simbiguity-chemistry/src/flames.rs`
- `GRAVITY` and `ROOM_KELVIN` in `crates/simbiguity-chemistry/src/flicker.rs`
- `Fuel::flame_diameter`, `Fuel::flame_height` and `PARAFFIN_WAX` (80 W, Hamins et al. 2005) in `crates/simbiguity-chemistry/src/fuels.rs`
- `in_range` and `ChemistryError::InvalidParameter` in `crates/simbiguity-chemistry/src/error.rs`
- `powf` in `crates/simbiguity-math/src/float.rs`
- Nothing equivalent exists: no plume temperature, virtual origin or radiant flux anywhere in `simbiguity-chemistry`, and `plume_speed`'s only caller outside the crate is the flame readouts in the chemistry bridge.

## Sources

The model card and doc comments must cite these, each confirmed with an open https link at build time:

- McCaffrey, B. J., *Purely Buoyant Diffusion Flames: Some Experimental Results*, NBSIR 79-1910, NIST (1979). This is open on the NIST publications site.
- Heskestad, G., "Engineering relations for fire plumes", *Fire Safety Journal* 7 (1984). This is the origin of the formula but is paywalled, so pair it with an open restatement, such as a NIST technical note or the U.S. NRC's fire dynamics tools documentation (NUREG-1805), which reproduce Heskestad's plume and virtual-origin equations.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `plume_excess_matches_the_textbook_case` | 24.9 K | ±0.5% | required | Q_c = 1 kW, z − z₀ = 1 m, T∞ = 293 K, c_p = 1.005 kJ/(kg·K), ρ = 1.2 kg/m³ |
| `doubling_height_divides_excess_by_2_to_the_5_3` | 3.175 | ±1e-6 | required | ratio at z − z₀ = 1 m and 2 m |
| `doubling_convected_heat_multiplies_excess_by_2_to_the_2_3` | 1.587 | ±1e-6 | required | ratio at fixed height |
| `unlit_flame_has_no_plume_excess` | 0 K | exact | required | as plume_speed |
| `inside_the_flame_excess_is_capped` | 800 K | exact | required | at 1 cm above the wick, and at heights ≤ z₀: finite, equal to the McCaffrey cap |
| `candle_virtual_origin` | 0.0073 m | ±2% | required | 0.083·0.08^0.4 − 1.02·0.0225 |
| `candle_plume_excess_at_10_cm` | 191.6 K | ±1% | required | paraffin candle, 293.15 K room, simbiguity's air constants |
| `candle_plume_excess_at_20_cm` | 56.6 K | ±1% | required | same |
| `candle_plume_excess_falls_with_height` | 1 | exact | required | strictly decreasing over 2–20 cm, in 1 cm steps |
| `warmer_room_gives_a_hotter_plume` | 198.2 K | ±1% | target | at 10 cm, room at 303.15 K (thinner air) |
| `candle_radiant_flux_at_10_cm` | 191.0 W/m² | ±1% | required | 0.3 × 80 W / (4π·0.1²) |
| `negative_height_is_refused` | 1 | exact | required | negative or non-finite height or distance, or ambient ≤ 0 K, gives InvalidParameter |

## Scenarios to Demonstrate

- The flames demo's candle readouts: plume temperature at 10 and 20 cm and the radiant flux at 10 cm, beside the plume speed
- The same candle snuffed: every plume readout drops to zero
- The candle's setting turned down: plume temperatures fall by the ⅔ power of the convected heat