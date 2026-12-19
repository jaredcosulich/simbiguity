// wgpu-uniforms.js — unified 256-byte-aligned uniform layout, per-program
// uniform banks, and generated WGSL Uniforms preamble matching every slot in
// `command-decode.js::UNIFORMS` plus `u_lights[32]` and target metadata.

import { CommandBufferError, LIGHT_STRIDE, MAX_LIGHTS, UNIFORMS } from "./command-decode.js";

/** Minimum WebGPU dynamic uniform buffer offset alignment (bytes). */
export const UNIFORM_ALIGN_BYTES = 256;

const MAT4_SLOTS = new Set([0, 1, 14, 15, 16, 17, 23, 24, 81, 82]);
const F32_SLOTS = new Set([6, 7, 9, 10, 13, 41, 58, 80]);

const SCALAR_VEC_MAP = Object.freeze({
  6: { field: "u_scalars0", lane: 0 }, // u_emissive
  7: { field: "u_scalars0", lane: 1 }, // u_scale
  9: { field: "u_scalars0", lane: 2 }, // u_exposure
  10: { field: "u_scalars0", lane: 3 }, // u_ambient
  13: { field: "u_scalars1", lane: 0 }, // u_linearOut
  41: { field: "u_scalars1", lane: 1 }, // u_parallax
  58: { field: "u_scalars1", lane: 2 }, // u_transmissionDiffuse
  80: { field: "u_scalars1", lane: 3 }, // u_shadowFrame
});

function buildLayout() {
  const fields = [];
  const slotInfo = new Array(UNIFORMS.length);
  let floatOffset = 0;

  const pushField = (name, wgslType, floats) => {
    const off = floatOffset;
    fields.push({ name, wgslType, floatOffset: off, floats });
    floatOffset += floats;
    return off;
  };

  // 1. All mat4 uniforms (u_shadowMat[0..3] grouped as array<mat4x4<f32>, 4>).
  for (let s = 0; s < UNIFORMS.length; s++) {
    if (!MAT4_SLOTS.has(s)) continue;
    if (s === 14) {
      const base = pushField("u_shadowMat", "array<mat4x4<f32>, 4>", 64);
      for (let k = 0; k < 4; k++) {
        slotInfo[14 + k] = { kind: "mat4", floatOffset: base + k * 16 };
      }
      continue;
    }
    if (s > 14 && s <= 17) continue;
    const off = pushField(UNIFORMS[s], "mat4x4<f32>", 16);
    slotInfo[s] = { kind: "mat4", floatOffset: off };
  }

  // 2. All vec4 uniforms (u_shadowParams[0..3] grouped as array<vec4<f32>, 4>).
  for (let s = 0; s < UNIFORMS.length; s++) {
    if (MAT4_SLOTS.has(s) || F32_SLOTS.has(s)) continue;
    if (s === 18) {
      const base = pushField("u_shadowParams", "array<vec4<f32>, 4>", 16);
      for (let k = 0; k < 4; k++) {
        slotInfo[18 + k] = { kind: "vec4", floatOffset: base + k * 4 };
      }
      continue;
    }
    if (s > 18 && s <= 21) continue;
    const off = pushField(UNIFORMS[s], "vec4<f32>", 4);
    slotInfo[s] = { kind: "vec4", floatOffset: off };
  }

  // 3. Packed scalar f32 uniforms (two vec4s for strict 16-byte WGSL alignment).
  const s0Off = pushField("u_scalars0", "vec4<f32>", 4);
  const s1Off = pushField("u_scalars1", "vec4<f32>", 4);
  for (const [slotStr, entry] of Object.entries(SCALAR_VEC_MAP)) {
    const s = Number(slotStr);
    const base = entry.field === "u_scalars0" ? s0Off : s1Off;
    slotInfo[s] = { kind: "f32", floatOffset: base + entry.lane };
  }

  // 4. PBR lights array (MAX_LIGHTS * 4 vec4s = 32 vec4s = 128 floats).
  const lightsOffset = pushField("u_lights", "array<vec4<f32>, 32>", MAX_LIGHTS * LIGHT_STRIDE);

  // 5. Runtime metadata:
  //    u_meta0 = (lightCount, targetWidth, targetHeight, viewportY)
  //    u_meta1 = (viewportX, viewportWidth, viewportHeight, yFlip)
  const meta0Offset = pushField("u_meta0", "vec4<f32>", 4);
  const meta1Offset = pushField("u_meta1", "vec4<f32>", 4);

  const rawBytes = floatOffset * 4;
  const strideBytes = Math.ceil(rawBytes / UNIFORM_ALIGN_BYTES) * UNIFORM_ALIGN_BYTES;
  const strideFloats = strideBytes / 4;

  for (let s = 0; s < UNIFORMS.length; s++) {
    if (!slotInfo[s]) {
      throw new Error(`Uniform slot ${s} (${UNIFORMS[s]}) missing from WebGPU layout`);
    }
  }

  return {
    fields: Object.freeze(fields),
    slotInfo: Object.freeze(slotInfo),
    lightsOffset,
    meta0Offset,
    meta1Offset,
    rawBytes,
    strideBytes,
    strideFloats,
  };
}

const LAYOUT = buildLayout();

export const UNIFORM_FIELDS = LAYOUT.fields;
export const SLOT_LAYOUT = LAYOUT.slotInfo;
export const LIGHTS_FLOAT_OFFSET = LAYOUT.lightsOffset;
export const META0_FLOAT_OFFSET = LAYOUT.meta0Offset;
export const META1_FLOAT_OFFSET = LAYOUT.meta1Offset;
export const UNIFORM_RAW_BYTES = LAYOUT.rawBytes;
export const UNIFORM_STRIDE_BYTES = LAYOUT.strideBytes;
export const UNIFORM_STRIDE_FLOATS = LAYOUT.strideFloats;

/** Builds the shared WGSL preamble declaring `Uniforms`, Group 0 bindings, and GL-parity helpers. */
export function buildWgslUniformsPreamble() {
  const lines = [
    "struct Uniforms {",
    ...UNIFORM_FIELDS.map((f) => `  ${f.name}: ${f.wgslType},`),
    "};",
    "@group(0) @binding(0) var<uniform> u: Uniforms;",
    "@group(0) @binding(1) var s_linear_repeat: sampler;",
    "@group(0) @binding(2) var s_linear_clamp: sampler;",
    "@group(0) @binding(3) var s_nearest_clamp: sampler;",
    "@group(0) @binding(4) var s_linear_repeat_3d: sampler;",
    "fn u_emissive() -> f32 { return u.u_scalars0.x; }",
    "fn u_scale() -> f32 { return u.u_scalars0.y; }",
    "fn u_exposure() -> f32 { return u.u_scalars0.z; }",
    "fn u_ambient() -> f32 { return u.u_scalars0.w; }",
    "fn u_linearOut() -> f32 { return u.u_scalars1.x; }",
    "fn u_parallax() -> f32 { return u.u_scalars1.y; }",
    "fn u_transmissionDiffuse() -> f32 { return u.u_scalars1.z; }",
    "fn u_shadowFrame() -> f32 { return u.u_scalars1.w; }",
    "fn u_lightCount() -> i32 { return i32(u.u_meta0.x + 0.5); }",
    "fn gl_clip_to_wgpu(clip: vec4<f32>) -> vec4<f32> {",
    "  return vec4<f32>(clip.x, clip.y, clip.z * 0.5 + clip.w * 0.5, clip.w);",
    "}",
    "fn gl_frag_coord(pos: vec4<f32>) -> vec2<f32> {",
    "  return vec2<f32>(pos.x, u.u_meta0.z - pos.y);",
    "}",
    "fn gl_uv_to_wgpu(uv: vec2<f32>) -> vec2<f32> {",
    "  return vec2<f32>(uv.x, 1.0 - uv.y);",
    "}",
    "fn wgpu_uv_to_ndc(uv: vec2<f32>) -> vec2<f32> {",
    "  return vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);",
    "}",
    "fn ndc_to_wgpu_uv(ndc: vec2<f32>) -> vec2<f32> {",
    "  return vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);",
    "}",
  ];
  return `${lines.join("\n")}\n`;
}

export const WGSL_UNIFORMS_PREAMBLE = buildWgslUniformsPreamble();

/** Allocates a zero-initialised per-program uniform buffer (`UNIFORM_STRIDE_FLOATS` floats). */
export function createProgramUniformState() {
  return new Float32Array(UNIFORM_STRIDE_FLOATS);
}

/** Allocates an array of independent uniform states, one per program id. */
export function createUniformBank(programCount) {
  return Array.from({ length: programCount }, () => createProgramUniformState());
}

/** Writes a column-major 4x4 matrix into `state` for `slot`. */
export function writeUniformMat4(state, slot, value) {
  const info = SLOT_LAYOUT[slot];
  if (!info || info.kind !== "mat4") {
    throw new CommandBufferError(`slot ${slot} is not a mat4 uniform`);
  }
  const src = typeof value.subarray === "function" ? value.subarray(0, 16) : value.slice(0, 16);
  state.set(src, info.floatOffset);
}

/** Writes a 4-float vector into `state` for `slot`. */
export function writeUniformVec4(state, slot, value) {
  const info = SLOT_LAYOUT[slot];
  if (!info || info.kind !== "vec4") {
    throw new CommandBufferError(`slot ${slot} is not a vec4 uniform`);
  }
  const src = typeof value.subarray === "function" ? value.subarray(0, 4) : value.slice(0, 4);
  state.set(src, info.floatOffset);
}

/** Writes a scalar float into `state` for `slot`. */
export function writeUniformF32(state, slot, value) {
  const info = SLOT_LAYOUT[slot];
  if (!info || info.kind !== "f32") {
    throw new CommandBufferError(`slot ${slot} is not a f32 uniform`);
  }
  state[info.floatOffset] = value;
}

/** Writes packed lights (`count * 16` floats) and `lightCount` into `state`. */
export function writeUniformLights(state, count, value) {
  if (count < 0 || count > MAX_LIGHTS) {
    throw new CommandBufferError(`light count ${count} exceeds max ${MAX_LIGHTS}`);
  }
  if (count > 0) {
    const n = count * LIGHT_STRIDE;
    const src = typeof value.subarray === "function" ? value.subarray(0, n) : value.slice(0, n);
    state.set(src, LIGHTS_FLOAT_OFFSET);
  }
  state[META0_FLOAT_OFFSET] = count;
}

/** Stamps target dimensions, viewport metadata, and RT GI mode flag (`2.0` = active) into a uniform slice. */
export function stampUniformMeta(dst, dstFloatOffset, srcState, targetWidth, targetHeight, viewport, rtGiFlag = 1.0) {
  dst.set(srcState, dstFloatOffset);
  dst[dstFloatOffset + META0_FLOAT_OFFSET + 1] = targetWidth;
  dst[dstFloatOffset + META0_FLOAT_OFFSET + 2] = targetHeight;
  dst[dstFloatOffset + META0_FLOAT_OFFSET + 3] = viewport.y;
  dst[dstFloatOffset + META1_FLOAT_OFFSET + 0] = viewport.x;
  dst[dstFloatOffset + META1_FLOAT_OFFSET + 1] = viewport.width;
  dst[dstFloatOffset + META1_FLOAT_OFFSET + 2] = viewport.height;
  dst[dstFloatOffset + META1_FLOAT_OFFSET + 3] = rtGiFlag;
}
