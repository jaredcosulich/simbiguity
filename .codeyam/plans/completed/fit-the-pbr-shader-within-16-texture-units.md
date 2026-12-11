---
title: "Fit the PBR shader within 16 texture units"
mode: ui
createdAt: "2026-12-10T21:42:51Z"
source: manual
---

## Summary

The main lit-surface shader `site/js/shaders/pbr.frag` declares 17 texture samplers. WebGL2 only guarantees 16 per fragment shader (`MAX_TEXTURE_IMAGE_UNITS`), so on GPUs that report exactly 16 (Apple Silicon Macs commonly do) the `mesh.vert+pbr.frag` program fails to link. Every scene that draws meshes then dies with "Application Error … texture image units count exceeds MAX_TEXTURE_IMAGE_UNITS(16)". The texture-unit table in `site/js/gl-bindings.js` keeps to units 0–15 by letting samplers share units (projector and cloud shadow both use unit 12), but the link limit counts active sampler *uniforms*, not distinct units, so sharing doesn't help. The 17th sampler (`u_cloudShadowMap`, alongside `u_heightMap`) arrived in 3ffa85c7 (PR #5) and is on `main`.

Expected behaviour: every program links on any conforming WebGL2 GPU. The fix packs the four flat shadow maps (`u_shadow0..3`) into one `sampler2DArray` (`u_shadowMaps`), which takes pbr.frag from 17 samplers to 14 and leaves room to grow. A new test then fails the build if any shader declares more than 16 samplers.

## Key Decisions

- **Pack the flat shadow maps, not the cubes or the LUTs.** Flat shadow maps share one format (R32F, NEAREST, CLAMP_TO_EDGE) and the shader already picks one by slot index, so an array index replaces the `if (s == 0) … if (s == 1)` chain directly. Cube arrays (`samplerCubeArray`) don't exist in WebGL2. Merging `u_essLut` with `u_fresnelLut` would only free one slot (leaving pbr.frag at exactly 16, with no headroom). It's also tangled: `u_fresnelLut` is rebound per material and is reused through `texelFetch` at `gl_FragCoord` for transmission back-distance (pbr.frag ~line 1024).
- **Flat maps come in different sizes; one array still works.** `shadow_pass.rs` tiers lower-contribution lights down in resolution (`plan_sized`, `max_atlas_texels`), so the four flat maps aren't always the same size. The array is allocated at `shadow::MAP_SIZE` (1024, the largest a flat map can be). A smaller map draws into the bottom-left `size × size` corner of its layer. The shader scales its uv by `u_shadowParams[s].w / textureSize(u_shadowMaps, 0).x` (`.w` is already "pixels across" per slot, so no new uniform is needed). It clamps so the last texel row/column of a smaller map never reads past what was drawn.
- **Rust stays the source of truth for which layer a map lives in.** Today the shadow pass creates target `FIRST_TARGET + s` per slot and later emits `BindShadow { slot: s, target }`. The executor can't infer the layer at draw time without an implicit coupling. Recommended: the command stream says it explicitly: flat maps draw straight into layer `s` of the shared array (a draw-into-layer command analogous to `BindCubeFace`, decoded in `decode.rs` and `command-decode.js`). `BindShadow` stays for cubes. The build may choose the exact opcode shape. It must not hide slot→layer logic in JS (CLAUDE.md: "Keep logic out of the JS"), and it must not copy (blit) each map into the array every frame.
- **All three shadow readers switch together.** `air.frag` and `motes.frag` read `u_shadow0..3` too. Their counts are fine, but the binding (one array on one unit) changes for everyone, so they move to `u_shadowMaps` in the same change.
- **The guard is a static test over the shader sources**, not a runtime `getParameter` check. Node tests have no GPU, and a source check catches the regression at commit time on every machine, including ones with 32 units where the bug is invisible.

## Implementation

### 1. Shadow-map array in the executor

**File**: `site/js/gl-setup.js`

Replace the per-target flat `shadowTexture` path for `TARGET_SHADOW` with one executor-owned `TEXTURE_2D_ARRAY` (R32F, 4 layers × `MAP_SIZE²`, NEAREST, CLAMP_TO_EDGE) plus a depth renderbuffer. Drawing into slot `s` attaches layer `s` with `framebufferTextureLayer` and sets the viewport to the map's size. Cube shadow targets (`TARGET_SHADOW_CUBE`) are unchanged.

**File**: `site/js/gl-bindings.js`

- Replace `SHADOW_SLOTS` (four names) with one sampler `u_shadowMaps` on `SHADOW_UNIT` (3). Units 4–6 become free; document that in the unit table comments.
- `bindOneProgramSamplers`, `resetFrameTextures` and `bindShadowTarget` bind/unbind `TEXTURE_2D_ARRAY` on `SHADOW_UNIT` for flat maps, and keep the cube path as it is.
- Fix the `PROBE_UNIT` comment ("every lower one has a job").

**File**: `site/js/webgl2-executor.js`

Wire the new/changed shadow command(s) through the executor.

### 2. Command stream: flat maps draw into their slot's layer

**File**: `crates/simbiguity-render/src/shadow_pass.rs`

In `encode`, flat maps (non-`MapKind::Point`) draw into layer `slot` of the shadow array instead of creating their own `CreateTarget { format: ShadowMap }`. Point lights keep `ShadowCube` targets and `BindCubeFace`.

**File**: `crates/simbiguity-render/src/commands.rs`, `crates/simbiguity-render/src/decode.rs`, `site/js/command-decode.js`

Add/adjust the opcode in all three places, keeping the opcode table doc in `commands.rs` current. Update the Rust round-trip tests and `command-decode.test.js`.

### 3. Shaders read the array

**File**: `site/js/shaders/pbr.frag`, `site/js/shaders/air.frag`, `site/js/shaders/motes.frag`

Replace the four `uniform sampler2D u_shadowN;` declarations with `uniform highp sampler2DArray u_shadowMaps;`. In each `stored()` flat branch, sample `textureLod(u_shadowMaps, vec3(uv * scale, float(s)), 0.0).r`, where `scale = u_shadowParams[s].w / float(textureSize(u_shadowMaps, 0).x)`. Clamp `uv * scale` to the drawn region (half a texel inside its edge). Update the shadow comment block above the uniforms.

### 4. Sampler-budget test

**New file**: `site/js/shader-limits.test.js`

Reads every `.frag` and `.vert` file in `site/js/shaders/`, strips comments, counts declared sampler uniforms (arrays count by length) and asserts each stage is ≤ 16. A failure message names the file and its samplers. See the Reproduction Test.

### 5. Update existing tests

**File**: `site/js/gl-bindings.test.js`, `site/js/webgl2-executor.test.js`, `site/js/gl-setup.test.js`

Tests that assert `u_shadow0 → 3` and the 2D shadow binds (gl-bindings.test.js "binds 2D and cube shadow targets…", webgl2-executor.test.js "WebGL2Executor shadows", gl-setup.test.js `createTarget(gl, 1024, 1024, TARGET_SHADOW)`) move to the array: `u_shadowMaps → SHADOW_UNIT`, `TEXTURE_2D_ARRAY` binds, layer attachment per slot. Each new or changed test keeps its `//` description comment.

## Reused existing code

- `bindOneProgramSamplers`, `resetFrameTextures`, `bindShadowTarget`, `SHADOW_UNIT`, `SHADOW_CUBE_UNIT` from `site/js/gl-bindings.js`
- `createTarget` / `shadowTexture` from `site/js/gl-setup.js`
- `MAP_SIZE`, `CUBE_SIZE`, `MAX_SHADOWS`, `FIRST_TARGET` from `crates/simbiguity-render/src/shadow.rs`
- `ShadowPass::encode` and `push_uniforms` in `crates/simbiguity-render/src/shadow_pass.rs`; `u_shadowParams[s].w` ("pixels across") already carries each map's size to the shader
- The existing node test setup (`node --test "site/**/*.test.js"`, as in `.codeyam/editor.json`) runs the new test with no extra wiring

## Reproduction Test

pbr.frag declares 17 sampler uniforms, more than the 16 WebGL2 guarantees per fragment shader, so its program fails to link on 16-unit GPUs.

**Target**: `site/js/shader-limits.test.js` (new) — run with
`codeyam-editor editor refresh-tests --test shader-limits`.

```js
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SHADERS = join(dirname(fileURLToPath(import.meta.url)), "shaders");

// WebGL2 promises every GPU at least 16 texture units per shader stage
// (MAX_TEXTURE_IMAGE_UNITS / MAX_VERTEX_TEXTURE_IMAGE_UNITS). Many GPUs
// offer more, so a shader can work on one laptop and fail to link on another.
const GUARANTEED_UNITS = 16;

/** The sampler uniforms a GLSL source declares, comments removed; `u_x[4]` counts as four. */
function samplers(src) {
  const code = src.replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "");
  const re = /^\s*uniform\s+(?:(?:lowp|mediump|highp)\s+)?[iu]?sampler\w*\s+(\w+)\s*(?:\[\s*(\d+)\s*\])?/gm;
  const found = [];
  for (const m of code.matchAll(re)) {
    for (let k = 0; k < Number(m[2] ?? 1); k++) found.push(m[1]);
  }
  return found;
}

describe("shader texture budget", () => {
  // Every shader must link on any WebGL2 GPU, so no stage may use more
  // samplers than the 16 the standard guarantees. Sharing a texture unit
  // between two samplers does not help: the limit counts sampler
  // uniforms. This test caught pbr.frag at 17.
  it("keeps every shader stage within the 16 guaranteed texture units", () => {
    const files = readdirSync(SHADERS).filter((f) => /\.(frag|vert)$/.test(f));
    assert.ok(files.includes("pbr.frag"), "shader directory not found");
    const over = files
      .map((f) => ({ f, s: samplers(readFileSync(join(SHADERS, f), "utf8")) }))
      .filter(({ s }) => s.length > GUARANTEED_UNITS)
      .map(({ f, s }) => `${f}: ${s.length} samplers (${s.join(", ")})`);
    assert.deepEqual(over, []);
  });
});
```

Status: PROPOSED — confirm red at execution. Expected failure: `deepEqual` reports `["pbr.frag: 17 samplers (u_projMap, u_cloudShadowMap, …, u_probes)"]` instead of `[]`.

Pass condition: no shader file over budget (required), and pbr.frag at 14 samplers or fewer after packing (17 − 4 + 1).

## Scenarios to Demonstrate

- A scene with a sun plus spot lights (several flat shadow maps, some tiered down to smaller resolutions): shadows look the same as before, with no edge artifacts on the smaller maps.
- A scene with point-light cube shadows alongside flat ones: cubes unchanged.
- An outdoor scene with volumetric cloud shadows and a projector lamp: links and renders (the 16-unit failure case).
- Air (god rays) and dust motes in a shadowed room: still shadowed correctly, since they read the same array.
- Manual: open the Live Preview in Chrome on an Apple Silicon Mac. No "failed to link" Application Error.