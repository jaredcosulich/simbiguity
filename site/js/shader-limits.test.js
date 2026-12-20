import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { WGSL_PROGRAMS } from "./wgpu-pipelines.js";

const SHADERS = join(dirname(fileURLToPath(import.meta.url)), "shaders");
const WGSL_SHADERS = join(SHADERS, "wgsl");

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

/** The sampled texture bindings a WGSL source declares, comments removed. */
function wgslTextures(src) {
  const code = src.replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "");
  const re = /@binding\(\d+\)\s+var\s+(\w+)\s*:\s*texture_\w+/gm;
  return [...code.matchAll(re)].map((m) => m[1]);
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

  // pbr.frag uses all 16 guaranteed WebGL2 units (including dedicated units 5
  // and 6 for u_skyIbl and u_reflProbes alongside the 2D shadow array on unit 3).
  it("keeps pbr.frag within the 16 guaranteed WebGL2 sampler units", () => {
    const count = samplers(readFileSync(join(SHADERS, "pbr.frag"), "utf8")).length;
    assert.ok(count <= GUARANTEED_UNITS, `expected pbr.frag to use <= ${GUARANTEED_UNITS} samplers, got ${count}`);
  });

  // Verifies every WGSL program file exists and stays within WebGPU core's 16 sampled textures per stage.
  it("keeps every WGSL shader present and within WebGPU 16-texture limit", () => {
    const files = readdirSync(WGSL_SHADERS).filter((f) => f.endsWith(".wgsl"));
    const referenced = [...new Set(WGSL_PROGRAMS.flat())];
    const missing = referenced.filter((f) => !files.includes(f));
    assert.deepEqual(missing, []);
    const over = files
      .map((f) => ({ f, t: wgslTextures(readFileSync(join(WGSL_SHADERS, f), "utf8")) }))
      .filter(({ t }) => t.length > GUARANTEED_UNITS)
      .map(({ f, t }) => `${f}: ${t.length} textures (${t.join(", ")})`);
    assert.deepEqual(over, []);
    const pbrCount = wgslTextures(readFileSync(join(WGSL_SHADERS, "pbr.wgsl"), "utf8")).length;
    assert.ok(pbrCount <= GUARANTEED_UNITS, `expected pbr.wgsl to use <= ${GUARANTEED_UNITS} textures, got ${pbrCount}`);
  });

  // Verifies ReSTIR GI and SVGF denoiser compute shaders stay within WebGPU core 1.0 storage-buffer and storage-texture budgets.
  it("keeps restir_gi and denoise compute shaders within WebGPU core 1.0 limits", () => {
    const restir = readFileSync(join(WGSL_SHADERS, "restir_gi.wgsl"), "utf8");
    const denoise = readFileSync(join(WGSL_SHADERS, "denoise.wgsl"), "utf8");
    const upsample = readFileSync(join(WGSL_SHADERS, "denoise_upsample.wgsl"), "utf8");
    assert.ok(restir.includes("fn probe_trace("));
    assert.ok(restir.includes("fn restir_initial("));
    assert.ok(restir.includes("fn restir_temporal("));
    assert.ok(restir.includes("fn restir_spatial("));
    assert.ok(denoise.includes("fn denoise_temporal("));
    assert.ok(denoise.includes("fn denoise_atrous("));
    assert.ok(upsample.includes("fn denoise_upsample("));
    const storageTexCount = (src) =>
      [...src.matchAll(/var\s+\w+\s*:\s*texture_storage_2d</g)].length;
    assert.ok(storageTexCount(denoise) <= 4, "denoise.wgsl must use <= 4 storage textures");
    assert.ok(storageTexCount(upsample) <= 4, "denoise_upsample.wgsl must use <= 4 storage textures");
    const group0StorageCount = (src) =>
      [...src.matchAll(/@group\(0\)\s+@binding\(\d+\)\s+var<storage/g)].length;
    assert.ok(group0StorageCount(restir) <= 6, "restir_gi.wgsl group 0 must leave storage slots for group 1");
  });

  // Verifies GLSL and WGSL per-node velocity shaders cancel TAA Halton jitter from u_cameraDof.xy, with WebGPU flipping Y to match top-down UVs.
  it("cancels Halton sub-pixel jitter in GLSL and WGSL velocity shaders", () => {
    const glsl = readFileSync(join(SHADERS, "velocity.frag"), "utf8");
    const wgsl = readFileSync(join(WGSL_SHADERS, "velocity.wgsl"), "utf8");
    assert.match(glsl, /currUv\s*=\s*currClip\.xy\s*\/\s*currClip\.w\s*\*\s*0\.5\s*\+\s*0\.5\s*-\s*u_cameraDof\.xy\s*\*\s*u_pass\.zw/);
    assert.match(wgsl, /vec2<f32>\(u\.u_cameraDof\.x,\s*-u\.u_cameraDof\.y\)\s*\*\s*u\.u_pass\.zw/);
    assert.match(wgsl, /currUv\s*=\s*ndc_to_wgpu_uv\(currClip\.xy\s*\/\s*currClip\.w\)\s*-\s*jitterUv/);
  });
});
