---
title: "Smooth shadow edges: no stair-steps from shadow-map texels"
mode: ui
createdAt: "2026-12-10T13:48:12Z"
source: manual
---

## Summary

Sun and moon shadows have **stair-stepped edges**: in the flagship room by moonlight, the window-frame shadows on the wall show a regular saw-tooth along every edge, softened by the blur but plainly visible (see the screenshot below). The steps are shadow-map texels. Three things in the current shadow path combine to show them, and this plan fixes all three so a shadow edge is a smooth gradient at any angle:

1. **Every filter tap snaps to the nearest texel.** The distance maps are `R32F` with `NEAREST` filtering (`site/js/gl-setup.js`, deliberately, because averaging distances invents surfaces). Each of the 16 PCF taps in `shadow_factor` (`site/js/shaders/pbr.frag`) is therefore a 0/1 comparison against one whole texel. The lit fraction jumps as the receiver crosses each texel boundary, which is the staircase.
2. **The filter can shrink to one texel.** The PCF radius is `clamp(penumbra_width(...), texel, limit)`. The moon (about 0.5°) behind a frame a metre from the wall has a penumbra of about a centimetre, smaller than a texel. So the disc is about one texel wide and cannot hide the steps.
3. **The texels are large and the noise is frozen.** The sun/moon map is one 1024² orthographic map fitted around *every* caster in the scene (`sun_view_projection` in `crates/simbiguity-render/src/shadow.rs`), so its texel is the scene's diameter / 1024, whatever the camera is looking at. The per-pixel disc rotation hashes only `gl_FragCoord`, so it is identical every frame, and temporal anti-aliasing has nothing to average.

Expected: a straight shadow edge at any angle to the map grid gives a lit fraction that varies smoothly along the edge. Ripple along the edge stays within 2%, and the near-camera texel is small enough that even a hard (moon-sized) penumbra shows no steps.

![Stair-stepped window-frame shadows by moonlight](assets/smooth-shadow-edges-no-stair-steps-from-shadow-map-texels/moonlight-staircase.png)

## Key Decisions

- **Bilinear-weighted comparisons, not bilinear distances.** Each tap reads its 2×2 texel neighbourhood with `texelFetch`, compares each texel separately, and blends the four 0/1 results by the tap's sub-texel position. This is the standard fix (the same thing hardware `sampler2DShadow` + `LINEAR` does). It keeps the "never average distances" rule in `gl-setup.js` and makes the lit fraction continuous in position. WebGL2 lacks `textureGather`, so four `texelFetch` per tap are needed. Taps drop from 16 to 12 to hold the cost (measured at execution).
- **A floor on the filter width of 1.5 texels** (`MIN_FILTER_TEXELS`, new constant shared by Rust and GLSL), so a near-hard penumbra still spans enough texels for the bilinear weights to smooth it. The penumbra's physical width still wins whenever it is larger.
- **The rotation changes every frame.** The disc angle hashes `gl_FragCoord` *and* the TAA frame index (an interleaved-gradient-noise offset by the Halton step already used for jitter), so TAA integrates many rotations into a clean edge. It is deterministic per frame index, so captures stay reproducible.
- **Sun and moon cascades fitted to the view.** The single map fitted to every caster is replaced by up to three cascades packed into one 2048² map (four 1024² quadrants, one slot, so `MAX_SHADOWS` is unchanged). Split distances are practical-split (Zhang et al. 2006, λ = 0.75) over a shadow distance. Each cascade fits the camera frustum slice clipped to the caster bounds, and is **texel-snapped** (box centre rounded to whole texels) so edges don't crawl as the camera moves. Casters outside a slice are kept by extending the box toward the light. An interior view like the flagship room then gets millimetre texels near the camera.
- **Rust is the reference.** As the shader is a port of `shadow.rs` throughout, a Rust mirror of the filter (`filter_lit_fraction`, over a synthetic distance map) is what the tests measure. The GLSL follows it line for line.

## Implementation

### 1. A Rust mirror of the filter, then the bilinear fix

**File**: `crates/simbiguity-render/src/shadow.rs`

First add `filter_lit_fraction(map, size, uv, radius_texels, angle, receiver_distance, bilinear: bool)`, mirroring the shader's PCF over `POISSON_DISK`, with today's nearest-texel behaviour as `bilinear = false`. The reproduction test below pins the staircase with it. Then implement the bilinear-weighted comparison, add `MIN_FILTER_TEXELS = 1.5`, and use it in the radius clamp.

### 2. Shader port

**File**: `site/js/shaders/pbr.frag`

In `stored` / `shadow_factor`: a `compare_bilinear` helper that does a 2×2 `texelFetch` (and the cube-map equivalent for point lights, through the face-local texel lookup already matched by `cube_faces_match_gpu_sampling`), the new radius floor, the per-frame rotation from a `u_shadowFrame` uniform, and cascade selection by view depth with a short blend band between cascades.

### 3. Frame index for the rotation

**File**: `crates/simbiguity-render/src/commands.rs`

Pass the TAA frame index (from `TaaHistory::frame` in `crates/simbiguity-render/src/taa.rs`) as a shadow uniform word. Decode it in `crates/simbiguity-render/src/decode.rs` and `site/js/command-decode.js`.

### 4. View-fitted, texel-snapped sun cascades

**Files**: `crates/simbiguity-render/src/shadow.rs`, `crates/simbiguity-render/src/shadow_pass.rs`

Add `sun_cascades(toward, camera, casters, shadow_distance) -> [Cascade; 3]` with practical splits, frustum-slice fitting and texel snapping. `plan_sized` for a sun or moon returns a cascaded map, and the atlas budget in `shadow_pass.rs` counts it as one 2048² allocation. Keep `sun_view_projection` as the fallback when no camera is given (headless tests).

### 5. Prove it on the scenes that showed it

**File**: `crates/simbiguity-render-wasm/src/flagship_scene/lighting.rs`

No logic change, only new scenarios: moonlight and noon window shadows close up. Recapture the shadows, sun, flagship-room and landscape scenario screenshots.

## Reused existing code

- `POISSON_DISK`, `penumbra_width`, `depth_bias`, `normal_offset_bias`, `sun_view_projection`, `plan_sized` from `crates/simbiguity-render/src/shadow.rs`
- `halton`, `jitter`, `TaaHistory` from `crates/simbiguity-render/src/taa.rs`
- `orthographic` from `crates/simbiguity-render/src/shadow.rs` and `Mat4::look_at` from `simbiguity-math`
- the shadow-atlas allocator in `crates/simbiguity-render/src/shadow_pass.rs`
- `shadowTexture` in `site/js/gl-setup.js` (unchanged: still `NEAREST`; the shader filters the comparisons)

## Reproduction Test

A straight shadow edge across the map grid gives a lit fraction that steps at every texel boundary, so it ripples along the edge instead of staying constant.

**Target**: `crates/simbiguity-render/src/shadow.rs` (its `#[cfg(test)] mod tests`). Run with `codeyam-editor editor refresh-tests --test filtered_edge_has_no_texel_staircase`.

```rust
/// A shadow edge drawn into the map at 30° to its texel grid, and a
/// receiver slid along that edge at a fixed distance from it. A real
/// shadow edge is straight, so the light it lets through must not change
/// as we slide along it. Comparing each filter tap against one whole texel
/// makes it jump at every texel boundary: the stair-steps you can see on a
/// wall. Weighting each tap's four nearest texels by where the tap falls
/// between them makes the answer smooth.
#[test]
fn filtered_edge_has_no_texel_staircase() {
    let size = 64usize;
    let angle = 30f64.to_radians();
    let (dx, dy) = (angle.cos(), angle.sin());
    // Distance map: an occluder (distance 1) on one side of the edge line
    // through the centre, nothing (FAR) on the other.
    let map: Vec<f32> = (0..size * size)
        .map(|i| {
            let (x, y) = ((i % size) as f64 + 0.5 - 32.0, (i / size) as f64 + 0.5 - 32.0);
            if x * dy - y * dx > 0.0 { 1.0 } else { FAR }
        })
        .collect();
    // Slide 0.25 texels off the edge, along it, in tenths of a texel.
    let samples: Vec<f64> = (0..80)
        .map(|k| {
            let t = -4.0 + k as f64 * 0.1;
            let (x, y) = (32.0 + t * dx + 0.25 * dy, 32.0 + t * dy - 0.25 * dx);
            filter_lit_fraction(&map, size, [x / size as f64, y / size as f64], 1.0, 0.0, 2.0, true)
        })
        .collect();
    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    let ripple = samples.iter().fold(0.0f64, |m, s| m.max((s - mean).abs()));
    assert!(ripple <= 0.02, "lit fraction ripples by {ripple:.3} along a straight edge");
}
```

Arguments of `filter_lit_fraction`: map, size, uv, radius in texels, disc angle, receiver distance, bilinear. Distances on the occluded side are 1.0, and the receiver is at 2.0, so the occluder is in front.

Status: PROPOSED — confirm red at execution. Step 1 lands the mirror with today's nearest-texel comparison as the only path, and the test runs with that path first. Expected failure: `ripple` well above 0.02 (on the order of 1/16 per texel step, about 0.06–0.25), reported by the assertion message. The geometry (64² map, 30°, 0.25-texel offset, 1-texel radius) is a starting point to confirm empirically: it must reproduce the staircase on the nearest path before it is trusted. If it does not, shift the offset or radius until the nearest path visibly steps, and keep that.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `filtered_edge_has_no_texel_staircase` | ≤ 0.02 | — | required | max ripple of lit fraction along a straight edge, bilinear path |
| `bilinear_filter_matches_nearest_far_from_edges` | 0 | 1e-12 | required | fully lit and fully shadowed regions unchanged |
| `filter_never_narrower_than_floor` | 1.5 | 0 | required | radius in texels for a zero-width penumbra |
| `cascades_cover_the_view_frustum` | 0 | 0 | required | frustum points (to shadow distance) outside every cascade |
| `cascade_snapping_is_stable_under_camera_motion` | 0 | 1e-9 | required | texel-grid phase change after moving the camera by sub-texel amounts |
| `practical_split_first_cascade` | 3.90 m | ±1% | required | near 0.1, far 40, 3 cascades, λ = 0.75: 0.75·0.1·400^(1/3) + 0.25·(0.1 + 39.9/3) |
| `flagship_near_cascade_texel` | ≤ 5 mm | — | target | interior view, first cascade |
| `shadow_filter_cost_1080p` | ≤ 1.5 ms | — | advisory | flagship room, all lights, GPU timer where available |

## Scenarios to Demonstrate

- Flagship room by moonlight: window-frame shadows on the wall with smooth edges (the screenshot case)
- Flagship room at noon: crisp but smooth sun shadows of the mullions on the floorboards
- Shadows demo: a thin rod's shadow rotating slowly through every angle to the texel grid, with no steps at any angle
- Walking toward a wall: the shadow edge stays smooth and does not crawl or shimmer as the camera moves
- Landscape at long range: the far cascade covers the distance and the near cascade stays sharp at your feet