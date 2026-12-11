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

  // Packing the four flat shadow maps into one sampler2DArray drops pbr.frag
  // from 17 samplers to 14, leaving headroom for future samplers without
  // hitting the 16-unit ceiling again.
  it("keeps pbr.frag at 14 samplers or fewer with headroom to grow", () => {
    const count = samplers(readFileSync(join(SHADERS, "pbr.frag"), "utf8")).length;
    assert.ok(count <= 14, `expected pbr.frag to use <= 14 samplers, got ${count}`);
  });
});
