---
title: "Apply (1 - g) reduced-scattering factor to subsurface diffuse albedo in ReSTIR GI"
mode: backend
createdAt: "2027-01-01T09:00:09Z"
source: proposed-plan
---

## Root cause
In `mat_diffuse_albedo`, subsurface materials (`kind == 8u`) compute their diffuse albedo directly from unreduced scattering `sigma_s` (`mat.v5.xyz`) divided by `sigma_s + sigma_a`, omitting the Henyey-Greenstein similarity scaling `(1 - g)` stored in `mat.v5.w` (`sss_g`). For strongly forward-scattering media like porcelain (`g = 0.967`), the unreduced scattering coefficient is ~30x larger than the reduced scattering coefficient `sigma_s' = sigma_s * (1 - g)`, inflating the indirect diffuse albedo toward 1.

## Evidence
- `fnd-ead576242b8a` (wrong-result): observed while diagnosing `prototype_matches_cpu_reference` after measured porcelain `g = 0.967` landed in `1f0e3a7d4`.
- Confirmed on HEAD (`79048f2755d98f41064b65d489096e8beae00a0a`) at `site/js/shaders/wgsl/restir_gi.wgsl:734` (`if (kind == 8u) { let s = max(mat.v5.xyz, vec3<f32>(0.0)); let a = max(mat.v4.xyz, vec3<f32>(0.0)); return s / max(s + a, vec3<f32>(1e-5)); }`), while `struct Material` at `site/js/shaders/wgsl/restir_gi.wgsl:66` packs `v5: vec4<f32>, // sigma_s.rgb, sss_g`.

## Smallest fix
In `site/js/shaders/wgsl/restir_gi.wgsl`, multiply `s` by `max(1.0 - clamp(mat.v5.w, -0.99, 0.99), 0.0)` inside `mat_diffuse_albedo` for `kind == 8u` (and add or update a shader parity test covering forward-scattering subsurface albedo under `site/integration/`).

## Cost of leaving it
Forward-scattering subsurface materials such as porcelain, marble, and skin receive overly bright indirect bounce lighting in ReSTIR GI and diverge from the CPU reference renderer.