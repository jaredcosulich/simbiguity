---
title: "Open sea and lakes: wind-driven ocean waves, foam and floating objects"
mode: ui
createdAt: "2026-12-08T00:28:31Z"
source: manual
dependsOn: ["outdoor-worlds-to-the-horizon-clipmap-terrain-instanced-forests-with-impostors-and-aerial-perspective", "glass-and-water-you-can-see-through-refraction-frosted-glass-absorption-by-thickness-and-dispersion"]
---

## Summary

The open sea is the largest natural surface there is, and its look is set by physics a learner can check: wind blowing over a long fetch builds a predictable spectrum of waves, long waves travel faster than short ones (dispersion), waves slow and steepen in shallow water, and crests break into foam when they get too steep. `simbiguity-waves` has a 2D ripple tank (`crates/simbiguity-waves/src/tank.rs`) and `simbiguity-fluids` simulates water in a box, but neither can make a sea to the horizon. This plan adds an **ocean and lake surface** to `simbiguity-waves`: Tessendorf's **FFT ocean** built from the **JONSWAP** spectrum for a wind speed and fetch, the full dispersion relation `ω² = g·k·tanh(k·h)` for any depth, choppy (horizontal) displacement, **whitecap foam** where the surface folds, and floating objects bobbing on it. A zero-dependency FFT is added to `simbiguity-math`.

## Key Decisions

- **Spectral ocean, not a fluid sim**: the surface is a sum of many sine waves with random phases and spectrum-weighted amplitudes, evaluated by inverse FFT on a tiling patch (Tessendorf 2001). This is what film and games use, it is exact linear wave theory, and it is cheap.
- **JONSWAP from wind and fetch** (Hasselmann et al. 1973), with Pierson–Moskowitz as the fully developed limit and a directional spreading function. The wind speed comes from the weather engine through the bridge.
- **Finite depth** via `tanh(kh)`, so a lake or shallow bay has slower, shorter waves; a per-cell depth map is out of scope for the FFT patch (stated), shoaling handled by a simple depth attenuation at shores.
- **FFT in `simbiguity-math`**: radix-2 Cooley–Tukey, complex type, 2D transform; deterministic (fixed butterfly order, no FMA). Useful later for audio spectra too.
- **Rendering**: displacement and normal textures from Rust, cascaded patches at 3 scales to hide tiling; water shading uses Fresnel and the absorption colour from the glass-and-water plan (a dependency); foam from the Jacobian of the displacement (`J < threshold`).
- **Buoyancy**: `height_at(x, z, t)` and `velocity_at` exposed so the physics bridge can float a boat or a bottle.

## Implementation

### 1. FFT

**New file**: `crates/simbiguity-math/src/fft.rs`

`Complex`, `fft_in_place`, `ifft_in_place`, `fft2d`; exported from `crates/simbiguity-math/src/lib.rs`.

### 2. Ocean

**New file**: `crates/simbiguity-waves/src/ocean.rs`

`OceanParams { wind_speed, wind_dir, fetch, depth, patch_size, resolution, seed }`, `Ocean::new`, `step(t)`, `height_at`, `displacement`, `normals`, `foam`. Spectra in `crates/simbiguity-waves/src/spectrum.rs` (new).

### 3. Bridge and rendering

**File**: `crates/simbiguity-waves-wasm/src/lib.rs`

Ocean exports; `site/js/shaders/ocean.vert` (new) samples three cascades; shading through `site/js/shaders/pbr.frag` water material.

### 4. Demo

**New file**: `site/demos/sea/index.html`

Wind slider from calm to gale, depth slider, a floating buoy, sunset over the sea.

## Reused existing code

- `TankParams` patterns and `WaveError` from `crates/simbiguity-waves/src/tank.rs` and `crates/simbiguity-waves/src/error.rs`
- `Rng` from `crates/simbiguity-core/src/rng.rs`
- `WeatherSim` wind from `crates/simbiguity-weather/src/evolve.rs` (via the bridge)
- water absorption and Fresnel from the glass-and-water plan
- clipmap rings from the outdoor-rendering plan for the far sea

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `fft_roundtrip_identity` | 0 | ≤ 1e-12 | required | ifft(fft(x)) − x, N = 256 |
| `fft_of_single_sine_is_one_bin` | 0 | ≤ 1e-12 | required | energy outside the bin |
| `deep_water_wavelength_8s_period` | 99.9 m | ±0.1% | required | λ = gT²/2π |
| `shallow_water_speed_2m_depth` | 4.43 m/s | ±0.5% | required | long wave, c = √(gh) |
| `pierson_moskowitz_significant_height_10ms` | 2.14 m | ±5% | required | Hs ≈ 0.21 U²/g, measured from the surface |
| `ocean_deterministic` | 0 | 0 | required | native vs WASM |
| `ocean_256_step_cost` | ≤ 2 ms | — | advisory | three 256² cascades, native |

## Scenarios to Demonstrate

- Calm sea at dawn, long low swell
- Force-7 gale with whitecaps and spray
- A shallow lake: short, slow waves
- A buoy bobbing and tilting on the swell