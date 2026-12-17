---
title: "Clouds at flight-simulator quality: detailed noise, multiple scattering, silver linings and temporal reprojection"
mode: ui
createdAt: "2026-12-17T14:08:25Z"
source: manual
dependsOn: ["realism-you-can-see-score-every-flagship-demo-at-full-resolution-against-a-high-sample-reference-including-detail-and"]
---

## Summary

Clouds at Flight Simulator quality. Clouds are what people look at most when flying, and ours are marched at quarter resolution with 20 primary and 3 light steps through a 32³ noise volume (`site/js/shaders/clouds.frag`, `crates/simbiguity-render/src/clouds.rs`). That gives soft, blobby shapes without the crisp billowing edges, dark bases, silver linings and shafts that make real clouds read as real. This plan raises cloud detail and lighting while keeping cloud placement from the weather simulation.

## Key Decisions

- Two-level noise: a 128³ base shape volume and a 32³ high-frequency erosion volume (curl-distorted), shaped by the weather engine's coverage and cloud-type maps.
- Lighting: Beer–powder approximation, a multiple-scattering approximation (several octaves of attenuated scattering), dual-lobe phase function for silver linings, and ambient from the prefiltered sky.
- Cost: temporal reprojection with checkerboard updates so each frame marches a fraction of pixels, adaptive step size, and early exit; higher step counts become affordable.
- Cloud shadows on the ground and god rays reuse the existing cloud shadow and air passes.

## Implementation

### 1. Noise volumes and weather maps

**File**: `crates/simbiguity-render/src/clouds.rs`

Base and detail volumes; coverage and type from `crates/simbiguity-render/src/cloud_coverage.rs`.

### 2. Cloud march and lighting

**File**: `site/js/shaders/clouds.frag`

New sampling, lighting and temporal reprojection.

### 3. Composition

**File**: `site/js/shaders/cloud_apply.frag`

Upsample with depth-aware filtering into the frame.

## Reused existing code

- `crates/simbiguity-render/src/clouds.rs`, `crates/simbiguity-render/src/cloud_coverage.rs`
- `site/js/shaders/cloud_shadow.frag`, `site/js/shaders/air.frag`
- `crates/simbiguity-weather` (cloud placement and type)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `cloud_detail_volume_size` | >= 128 | — | target | base shape volume edge |
| `clouds_flip_vs_reference` | ≤ 0.12 | — | target | realism board, cumulus scene |
| `clouds_pass_cost` | ≤ 3 ms | — | advisory | reference machine, 1080p |

## Scenarios to Demonstrate

- Cumulus field at midday with crisp tops and dark bases
- Sunset with silver linings and orange undersides
- Flying through a cloud layer
- Overcast stratus from the weather engine