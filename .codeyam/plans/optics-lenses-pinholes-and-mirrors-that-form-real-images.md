---
title: "Optics: lenses, pinholes and mirrors that form real images"
mode: ui
createdAt: "2026-12-06T15:34:46Z"
source: manual
dependsOn: ["hdr-rendering-with-physical-camera-exposure-filmic-tone-mapping-and-bloom"]
---

## Summary

Some of the most beautiful effects in an old house are optics: a pinhole in a shutter painting the garden upside-down on the wall (the camera obscura), a magnifying glass bringing a maker's mark into focus, spectacles, a telescope, a cylindrical mirror that un-stretches a distorted picture. simbiguity's renderer draws images; it has no model of how lenses, apertures and mirrors form them. This plan adds `simbiguity-optics`: geometric optics for thin and thick lenses, pinholes, plane, spherical and cylindrical mirrors, with image position, size, brightness and blur computed from real formulas, plus one renderer feature, a projected-image light, so a camera obscura's image on a wall has the brightness and sharpness physics says it should.

## Key Decisions

- **Geometric optics with the paraxial and thin-lens models first**, ray tracing through surfaces second. The thin-lens equation and pinhole formulas cover a camera obscura, a loupe and spectacles; exact ray tracing through spherical surfaces handles aberrations where a puzzle needs them (a cheap lens's blurry edge).
- **Brightness is photometry, not a guess.** An image's illuminance follows from the scene's luminance and the aperture's solid angle (E = L·A/f² for a small aperture on axis, with cos⁴ fall-off off axis). A pinhole image of a sunlit garden is a few lux; by moonlight it is invisible. Both are honest.
- **Blur from geometry and diffraction.** A pinhole's blur combines its geometric size with diffraction (an Airy disc), giving Rayleigh's optimum pinhole diameter; a lens's blur follows from defocus and aperture (depth of field).
- **Mirrors include cylinders and cones** for anamorphic art (a smeared picture that comes right in a curved mirror).
- **A projected-image light in the renderer.** A spot-like light carries a texture (for a camera obscura, a rendered view of the outside from the pinhole) and an illuminance from the optics crate. The renderer stays engine-agnostic: the game passes the numbers and texture through.
- **An engine crate, layer 3**, depending on `simbiguity-math` and foundation data only.

## Implementation

### 1. The crate

**New file**: `crates/simbiguity-optics/src/lib.rs`
**New file**: `crates/simbiguity-optics/src/lens.rs`
**New file**: `crates/simbiguity-optics/src/aperture.rs`
**New file**: `crates/simbiguity-optics/src/mirror.rs`

Thin and thick lenses, pinholes and stops, mirrors, image formation, brightness and blur, and a small paraxial ray tracer.

### 2. Projected-image light

**File**: `crates/simbiguity-render/src/scene.rs`

A `LightSource` variant (or a light attachment) that projects a texture into a frustum with a given illuminance and blur radius, drawn through the PBR and spectral paths and shadowed by the shadow plan's maps when present.

### 3. Model card, umbrella feature and demo

A `capabilities.toml` (assumptions: paraxial unless ray traced, monochromatic blur at 550 nm unless stated), an umbrella feature `optics`, and a camera obscura demo: a dark room, a hole whose diameter you set, a screen you move, and the image's brightness and sharpness changing as physics says.

## Reused existing code

- `Vec3` and `Quat` in `crates/simbiguity-math/src/vec.rs` and `crates/simbiguity-math/src/quat.rs`
- `LightSource::Spot` in `crates/simbiguity-render/src/scene.rs` as the starting point for the projected-image light
- `spot_candela` and `illuminance` in `crates/simbiguity-render/src/brdf.rs`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `thin_lens_image_distance` | 0.5 m | ±1e-12 | required | f = 0.4 m, object at 2 m |
| `thin_lens_magnification` | −0.25 | ±1e-12 | required | same |
| `rayleigh_pinhole_diameter` | 2.44 mm | ±0.01 mm | required | 1.9·√(fλ), f = 3 m, λ = 550 nm |
| `pinhole_image_illuminance` | 5.20e-4 lx | ±1% | required | L = 1000 cd/m², d = 2.44 mm, f = 3 m |
| `plane_mirror_image_is_as_far_behind` | 0 | ±1e-12 | required | distance difference |
| `projected_image_cost_at_1440p` | ≤ 0.5 ms | — | advisory | reference machine |

## Scenarios to Demonstrate

- A camera obscura in a dark room: open the hole wider and the image grows brighter and blurrier
- A magnifying glass over small engraved text: focus by moving it
- An anamorphic smear made whole in a cylindrical mirror