---
title: "perf -- Believable creatures and people: GPU skinned meshes driven by the existing locomotion rigs"
mode: ui
createdAt: "2026-12-21T21:03:27Z"
prefix: "perf"
order: 17
source: manual
---

## Summary

The creatures and people in the demos are built from rigid boxes and cylinders, which breaks the illusion as soon as they move (screenshots from 2026-12-21):

- **gaits**: the "Bay Horse in 3D Paddock" is a chain of brown boxes.
- **frozen-lake**: the walker and snowmobile are green blocks.
- **evolution**: the peppered moths are flat white and dark discs floating on the bark.
- **fireflies** and **flocks**: tiny billboards.

The locomotion physics is good. `crates/simbiguity-locomotion` drives segment rigs with CPGs, IK and spring-mass legs. What is missing is a skin. This plan adds skinned meshes, linear blend skinning driven by the existing segment transforms, so the animals and people look alive while the gait physics stays authoritative.

## Key Decisions

- **The physics drives the bones; the skin only follows.** The locomotion engine's segment transforms become the bone matrices. No animation clips are introduced, so the Froude number, footfalls and IK are unchanged.
- **Linear blend skinning in the vertex shader, with four weights per vertex.** It is written from scratch in `simbiguity-render` (no external dependencies) and documented as a teaching module. Bone palettes are uploaded as a uniform or storage array.
- **Meshes:** CC0 scanned or authored meshes converted offline to the engine's `.sbmesh` format with bone weights (`imported-model` already loads `.sbmesh`), or procedural generation for simple forms. Start with the horse, a human, a dog, a moth and a starling.
- **Moths sit on the bark with proper wings.** The camouflage the evolution demo teaches has to be judged against realistic bark.
- **Bounded cost.** GPU skinning stays well under 1 ms for the paddock; check it in the health sweep.

## Implementation

### 1. Skinning module

**New file**: `crates/simbiguity-render/src/skinning.rs`

Covers bone palettes, weight normalisation and the encode commands, plus the skinned variant of the PBR vertex shader in `site/js/shaders/`.

### 2. Rig to bones

**File**: `crates/simbiguity-locomotion/src/animal.rs`

Expose segment world transforms as a bone palette in a stable order.

### 3. Adopt it in the demos

**File**: `site/demos/gaits/scene-view.js`

Then `site/demos/frozen-lake/demo.js` and `site/demos/evolution/demo.js`.

## Reused existing code

- `crates/simbiguity-locomotion/src/ik.rs`, `crates/simbiguity-locomotion/src/cpg.rs` and `crates/simbiguity-locomotion/src/animal.rs`
- The `.sbmesh` loader used by `site/demos/imported-model/`

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `skinning_identity_palette_leaves_mesh_unchanged` | 0 | 1e-6 | required | max vertex displacement |
| `skinning_weights_normalise_to_one` | 1 | 1e-6 | required | |
| `skinned_horse_froude_unchanged` | 1.09 | ±0.01 | required | the trot Froude number is identical with the skin on |
| `gaits_interaction_frame_ms_p95` | ≤ 16.7 | — | target | health sweep |

## Scenarios to Demonstrate

- Gaits: a skinned horse walking, trotting and galloping with hoof contacts matching the footfall strip.
- Frozen-lake: a walker crossing the ice.
- Evolution: pale and dark moths resting on lichen bark.