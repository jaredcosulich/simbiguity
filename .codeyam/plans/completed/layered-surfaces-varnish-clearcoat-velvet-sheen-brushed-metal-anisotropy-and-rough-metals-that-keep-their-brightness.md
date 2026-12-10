---
title: "Layered surfaces: varnish clearcoat, velvet sheen, brushed-metal anisotropy and rough metals that keep their brightness"
mode: ui
createdAt: "2026-12-08T00:11:29Z"
source: manual
dependsOn: ["reference-renderer-for-every-material-mesh-path-tracing-ggx-importance-sampling-and-a-photo-mode"]
---

## Summary

Real surfaces are rarely one layer. Varnished oak is a clear glossy coat over a matte wood; velvet and wool have a soft rim of light from their fibres; brushed steel and satin stretch highlights into streaks; and every rough metal looks too dark today because single-scattering GGX throws away light that bounces twice between microfacets. The renderer's PBR model (`crates/simbiguity-render/src/brdf.rs`, ported line-for-line into `site/js/shaders/pbr.frag`) is only base colour + roughness + metallic. This plan adds the four standard extensions of a modern physically based surface — **clearcoat**, **sheen**, **anisotropy** and **multiple-scattering energy compensation** — to the Rust reference, the shader port, the scene `Material`, the reference path tracer, and the cited material catalog, so oak furniture, a velvet chair, a brushed-steel kettle and a lacquered box all read as their real material.

## Key Decisions

- **Follow the Filament / OpenPBR formulations** so every term has a citation a learner can read: clearcoat as a second GGX layer with fixed IOR 1.5 attenuating the base by `1 − F_c` (Filament §4.9); sheen with the Charlie distribution and Neubelt visibility (Estevez & Kulla 2017); anisotropic GGX with separate `α_t`, `α_b` (Burley 2012); multiscatter compensation by Kulla & Conty 2017 (scale specular by `1 + F₀(1/E_ss − 1)`).
- **Energy compensation uses a small precomputed table generated in Rust** (directional albedo `E(μ, roughness)`, 32×32), shipped as a texture through the existing `Texture` path. No hand-copied numbers; a test regenerates it and compares.
- **New fields on `scene::Material` default to "off"**, so every existing scene renders bit-identically and existing screenshots stay valid; the new uniforms are packed into one or two `vec4`s to keep the uniform budget.
- **Catalog fields are cited** like every other `Look` value: `clearcoat` (thickness-free strength and roughness), `sheen` (colour, roughness), `anisotropy` (strength, direction from the tangent). Varnished oak, lacquer, velvet (new), wool carpet, brushed steel (new) and satin (new) get them.
- **The shader stays a port**: every GLSL function names its Rust twin, as `env_brdf` already does.

## Implementation

### 1. Reference formulas

**File**: `crates/simbiguity-render/src/brdf.rs`

Add `clearcoat_lobe`, `charlie_d`, `neubelt_v`, `ggx_d_aniso`, `smith_v_aniso`, and `multiscatter_scale`, plus extend `brdf()` to combine them. Teaching doc comments for each.

### 2. Scene material and draw commands

**File**: `crates/simbiguity-render/src/scene.rs`

Add `clearcoat`, `clearcoat_roughness`, `sheen_color`, `sheen_roughness`, `anisotropy`, `anisotropy_rotation` to `Material`, defaulting to zero; encode them in the material command words (`crates/simbiguity-render/src/commands.rs`) and decode (`crates/simbiguity-render/src/decode.rs`).

### 3. Shader port

**File**: `site/js/shaders/pbr.frag`

Port the four extensions; bind the energy-compensation table. Tangents come from the mesh (already needed for normal maps).

### 4. Path tracer lobes

**File**: `crates/simbiguity-render/src/pathtrace.rs`

Add `Clearcoat`, `Sheen` and anisotropic GGX variants to the BSDF enum from the reference-renderer plan, with importance sampling, so photo mode shows them and the live shader can be compared against it.

### 5. Cited catalog values

**File**: `crates/simbiguity-materials/src/lib.rs` and `crates/simbiguity-materials/src/catalog.rs`

Add an optional `Layers` (new) block to `Look`; fill it for oak (varnished finish), walnut, leather, wool-carpet, cotton, linen, steel, and add velvet, satin and brushed-steel entries with sources. Extend `apply_finish` in `crates/simbiguity-materials/src/modifiers.rs` so a varnished `Finish` sets a clearcoat rather than only lowering roughness.

## Reused existing code

- `ggx_d`, `visibility`, `schlick_f`, `alpha`, `brdf` from `crates/simbiguity-render/src/brdf.rs`
- `env_brdf` from `crates/simbiguity-render/src/screen_gi.rs` (split-sum; extend for clearcoat)
- `apply_finish`, `Finish` from `crates/simbiguity-materials/src/modifiers.rs`
- `fresnel_f0` from `crates/simbiguity-materials/src/derived.rs`
- the furnace-test harness and BSDF enum from the reference-renderer plan

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `multiscatter_white_furnace_is_energy_conserving` | 1.0 | ±0.02 | required | white metal, roughness 1, path-traced |
| `rough_metal_without_compensation_loses_light` | ≤ 0.8 | — | required | roughness 1 single-scatter, shows why it is needed |
| `clearcoat_head_on_reflects_four_percent` | 0.04 | ±1e-4 | required | IOR 1.5 coat at normal incidence |
| `isotropic_aniso_matches_ggx` | 0 | 1e-12 | required | anisotropy 0 reduces to `ggx_d` |
| `charlie_sheen_normalised` | 1.0 | ±1e-3 | required | ∫ D cosθ dω over the hemisphere |
| `shader_matches_rust_brdf` | 0 | ≤ 1% | target | per-pixel difference on the materials demo test grid |

## Scenarios to Demonstrate

- Materials demo: varnished vs raw oak, same lighting
- Velvet and satin cushions at grazing light (sheen rim)
- Brushed-steel kettle with a stretched highlight, rotated anisotropy
- Rough gold sphere before/after energy compensation
- Existing scene unchanged (all new fields zero) — screenshot identical