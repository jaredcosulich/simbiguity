// wgpu-uniforms.js — split 256-byte-aligned per-pass and per-draw uniform
// layouts, per-program uniform banks, and generated WGSL Uniforms / DrawUniforms
// preamble matching every slot in `command-decode.js::UNIFORMS` plus `u_lights[32]`
// and target metadata.

import {
  CommandBufferError,
  F32_UNIFORM_SLOTS,
  LIGHT_SPECTRAL_STRIDE,
  LIGHT_STRIDE,
  MAT4_UNIFORM_SLOTS,
  MAX_LIGHTS,
  UNIFORMS,
} from "./command-decode.js";

/** Minimum WebGPU dynamic uniform buffer offset alignment (bytes). */
export const UNIFORM_ALIGN_BYTES = 256;

const MAT4_SLOTS = new Set(MAT4_UNIFORM_SLOTS);
const F32_SLOTS = new Set(F32_UNIFORM_SLOTS);

/** Per-draw uniform slots packed into the 256-byte `DrawUniforms` block (binding 5). */
const DRAW_MAT4_SLOTS = new Set([1]); // u_model
const DRAW_VEC4_SLOTS = new Set([
  2,   // u_color
  8,   // u_surface
  11,  // u_uvScale
  37,  // u_coat
  38,  // u_sheen
  40,  // u_subsurface
  79,  // u_triplanar
  86,  // u_bakedParams
  102, // u_surfaceDetail
  126, // u_wearBare
  127, // u_wearTint
]);

const PASS_SCALAR_MAP = Object.freeze({
  9: { lane: 0 },  // u_exposure
  10: { lane: 1 }, // u_ambient
  13: { lane: 2 }, // u_linearOut
  80: { lane: 3 }, // u_shadowFrame
});

const DRAW_SCALAR_MAP = Object.freeze({
  6: { lane: 0 },  // u_emissive
  7: { lane: 1 },  // u_scale
  41: { lane: 2 }, // u_parallax
  58: { lane: 3 }, // u_transmissionDiffuse
});

function buildLayout() {
  const passFields = [];
  const drawFields = [];
  const slotInfo = new Array(UNIFORMS.length);
  let passFloatOffset = 0;
  let drawFloatOffset = 0;

  const pushPassField = (name, wgslType, floats) => {
    const off = passFloatOffset;
    passFields.push({ name, wgslType, floatOffset: off, floats });
    passFloatOffset += floats;
    return off;
  };

  const pushDrawField = (name, wgslType, floats) => {
    const off = drawFloatOffset;
    drawFields.push({ name, wgslType, floatOffset: off, floats });
    drawFloatOffset += floats;
    return off;
  };

  // --- PassUniforms (binding 0: per-pass / per-frame data) ---

  // 1. Pass mat4 uniforms (u_shadowMat[0..3] grouped as array<mat4x4<f32>, 4>).
  for (let s = 0; s < UNIFORMS.length; s++) {
    if (!MAT4_SLOTS.has(s) || DRAW_MAT4_SLOTS.has(s)) continue;
    if (s === 14) {
      const base = pushPassField("u_shadowMat", "array<mat4x4<f32>, 4>", 64);
      for (let k = 0; k < 4; k++) {
        slotInfo[14 + k] = { kind: "mat4", block: "pass", floatOffset: base + k * 16, localFloatOffset: base + k * 16 };
      }
      continue;
    }
    if (s > 14 && s <= 17) continue;
    const off = pushPassField(UNIFORMS[s], "mat4x4<f32>", 16);
    slotInfo[s] = { kind: "mat4", block: "pass", floatOffset: off, localFloatOffset: off };
  }

  // 2. Pass vec4 uniforms (u_shadowParams[0..3] grouped as array<vec4<f32>, 4>).
  for (let s = 0; s < UNIFORMS.length; s++) {
    if (MAT4_SLOTS.has(s) || F32_SLOTS.has(s) || DRAW_VEC4_SLOTS.has(s)) continue;
    if (s === 18) {
      const base = pushPassField("u_shadowParams", "array<vec4<f32>, 4>", 16);
      for (let k = 0; k < 4; k++) {
        slotInfo[18 + k] = { kind: "vec4", block: "pass", floatOffset: base + k * 4, localFloatOffset: base + k * 4 };
      }
      continue;
    }
    if (s > 18 && s <= 21) continue;
    const off = pushPassField(UNIFORMS[s], "vec4<f32>", 4);
    slotInfo[s] = { kind: "vec4", block: "pass", floatOffset: off, localFloatOffset: off };
  }

  // 3. Packed pass f32 scalars (one vec4 for strict 16-byte WGSL alignment).
  const passScalarsOff = pushPassField("u_passScalars", "vec4<f32>", 4);
  for (const [slotStr, entry] of Object.entries(PASS_SCALAR_MAP)) {
    const s = Number(slotStr);
    const off = passScalarsOff + entry.lane;
    slotInfo[s] = { kind: "f32", block: "pass", floatOffset: off, localFloatOffset: off };
  }

  // 4. PBR lights array (MAX_LIGHTS * 4 vec4s = 32 vec4s = 128 floats).
  const lightsOffset = pushPassField("u_lights", "array<vec4<f32>, 32>", MAX_LIGHTS * LIGHT_STRIDE);

  // 4b. PBR per-light 8-band spectra (MAX_LIGHTS * 2 vec4s = 16 vec4s = 64 floats).
  const lightBandsOffset = pushPassField(
    "u_lightBands",
    "array<vec4<f32>, 16>",
    MAX_LIGHTS * LIGHT_SPECTRAL_STRIDE,
  );

  // 5. Skinned mesh bone palette (up to 32 column-major mat4x4 = 512 floats).
  const bonesOffset = pushPassField("u_bones", "array<mat4x4<f32>, 32>", 32 * 16);

  // 6. Runtime metadata:
  //    u_meta0 = (lightCount, targetWidth, targetHeight, viewportY)
  //    u_meta1 = (viewportX, viewportWidth, viewportHeight, rtGiFlag)
  const meta0Offset = pushPassField("u_meta0", "vec4<f32>", 4);
  const meta1Offset = pushPassField("u_meta1", "vec4<f32>", 4);

  const passRawBytes = passFloatOffset * 4;
  const passStrideBytes = Math.ceil(passRawBytes / UNIFORM_ALIGN_BYTES) * UNIFORM_ALIGN_BYTES;
  const passStrideFloats = passStrideBytes / 4;

  // --- DrawUniforms (binding 5: compact 256-byte per-draw block) ---

  const drawBankOffset = passStrideFloats;

  // 1. Per-draw mat4 uniforms (u_model).
  for (let s = 0; s < UNIFORMS.length; s++) {
    if (!DRAW_MAT4_SLOTS.has(s)) continue;
    const localOff = pushDrawField(UNIFORMS[s], "mat4x4<f32>", 16);
    slotInfo[s] = { kind: "mat4", block: "draw", floatOffset: drawBankOffset + localOff, localFloatOffset: localOff };
  }

  // 2. Per-draw vec4 uniforms.
  for (let s = 0; s < UNIFORMS.length; s++) {
    if (!DRAW_VEC4_SLOTS.has(s)) continue;
    const localOff = pushDrawField(UNIFORMS[s], "vec4<f32>", 4);
    slotInfo[s] = { kind: "vec4", block: "draw", floatOffset: drawBankOffset + localOff, localFloatOffset: localOff };
  }

  // 3. Packed per-draw f32 scalars (one vec4).
  const drawScalarsOff = pushDrawField("u_drawScalars", "vec4<f32>", 4);
  for (const [slotStr, entry] of Object.entries(DRAW_SCALAR_MAP)) {
    const s = Number(slotStr);
    const localOff = drawScalarsOff + entry.lane;
    slotInfo[s] = { kind: "f32", block: "draw", floatOffset: drawBankOffset + localOff, localFloatOffset: localOff };
  }

  const drawRawBytes = drawFloatOffset * 4;
  const drawStrideBytes = Math.ceil(drawRawBytes / UNIFORM_ALIGN_BYTES) * UNIFORM_ALIGN_BYTES;
  const drawStrideFloats = drawStrideBytes / 4;

  const rawBytes = passRawBytes + drawRawBytes;
  const strideBytes = passStrideBytes + drawStrideBytes;
  const strideFloats = passStrideFloats + drawStrideFloats;

  for (let s = 0; s < UNIFORMS.length; s++) {
    if (!slotInfo[s]) {
      throw new Error(`Uniform slot ${s} (${UNIFORMS[s]}) missing from WebGPU layout`);
    }
  }

  return {
    fields: Object.freeze([...passFields, ...drawFields]),
    passFields: Object.freeze(passFields),
    drawFields: Object.freeze(drawFields),
    slotInfo: Object.freeze(slotInfo),
    lightsOffset,
    lightBandsOffset,
    bonesOffset,
    meta0Offset,
    meta1Offset,
    passRawBytes,
    passRawFloats: passFloatOffset,
    passStrideBytes,
    passStrideFloats,
    drawRawBytes,
    drawRawFloats: drawFloatOffset,
    drawStrideBytes,
    drawStrideFloats,
    drawBankOffset,
    rawBytes,
    strideBytes,
    strideFloats,
  };
}

const LAYOUT = buildLayout();

export const UNIFORM_FIELDS = LAYOUT.fields;
export const PASS_UNIFORM_FIELDS = LAYOUT.passFields;
export const DRAW_UNIFORM_FIELDS = LAYOUT.drawFields;
export const SLOT_LAYOUT = LAYOUT.slotInfo;
export const LIGHTS_FLOAT_OFFSET = LAYOUT.lightsOffset;
export const LIGHT_BANDS_FLOAT_OFFSET = LAYOUT.lightBandsOffset;
export const BONES_FLOAT_OFFSET = LAYOUT.bonesOffset;
export const MAX_BONES = 32;
export const META0_FLOAT_OFFSET = LAYOUT.meta0Offset;
export const META1_FLOAT_OFFSET = LAYOUT.meta1Offset;
export const PASS_UNIFORM_RAW_BYTES = LAYOUT.passRawBytes;
export const PASS_UNIFORM_RAW_FLOATS = LAYOUT.passRawFloats;
export const PASS_UNIFORM_STRIDE_BYTES = LAYOUT.passStrideBytes;
export const PASS_UNIFORM_STRIDE_FLOATS = LAYOUT.passStrideFloats;
export const DRAW_UNIFORM_RAW_BYTES = LAYOUT.drawRawBytes;
export const DRAW_UNIFORM_RAW_FLOATS = LAYOUT.drawRawFloats;
export const DRAW_UNIFORM_STRIDE_BYTES = LAYOUT.drawStrideBytes;
export const DRAW_UNIFORM_STRIDE_FLOATS = LAYOUT.drawStrideFloats;
export const DRAW_UNIFORM_BANK_OFFSET = LAYOUT.drawBankOffset;
export const UNIFORM_RAW_BYTES = LAYOUT.rawBytes;
export const UNIFORM_STRIDE_BYTES = LAYOUT.strideBytes;
export const UNIFORM_STRIDE_FLOATS = LAYOUT.strideFloats;

/** Returns `true` when uniform `slot` lives in the compact per-draw block (`DrawUniforms`). */
export function isDrawUniformSlot(slot) {
  return SLOT_LAYOUT[slot]?.block === "draw";
}

/** Builds the shared WGSL preamble declaring `Uniforms`, `DrawUniforms`, Group 0 bindings, and GL-parity helpers. */
export function buildWgslUniformsPreamble() {
  const lines = [
    "struct Uniforms {",
    ...PASS_UNIFORM_FIELDS.map((f) => `  ${f.name}: ${f.wgslType},`),
    "};",
    "struct DrawUniforms {",
    ...DRAW_UNIFORM_FIELDS.map((f) => `  ${f.name}: ${f.wgslType},`),
    "};",
    "@group(0) @binding(0) var<uniform> u: Uniforms;",
    "@group(0) @binding(1) var s_linear_repeat: sampler;",
    "@group(0) @binding(2) var s_linear_clamp: sampler;",
    "@group(0) @binding(3) var s_nearest_clamp: sampler;",
    "@group(0) @binding(4) var s_linear_repeat_3d: sampler;",
    "@group(0) @binding(5) var<uniform> ud: DrawUniforms;",
    "fn u_emissive() -> f32 { return ud.u_drawScalars.x; }",
    "fn u_scale() -> f32 { return ud.u_drawScalars.y; }",
    "fn u_exposure() -> f32 { return u.u_passScalars.x; }",
    "fn u_ambient() -> f32 { return u.u_passScalars.y; }",
    "fn u_linearOut() -> f32 { return u.u_passScalars.z; }",
    "fn u_parallax() -> f32 { return ud.u_drawScalars.z; }",
    "fn u_transmissionDiffuse() -> f32 { return ud.u_drawScalars.w; }",
    "fn u_shadowFrame() -> f32 { return u.u_passScalars.w; }",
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

/** Allocates a zero-initialised per-program uniform buffer (`[pass | draw]` contiguous floats) with identity bone matrices. */
export function createProgramUniformState() {
  const state = new Float32Array(UNIFORM_STRIDE_FLOATS);
  for (let b = 0; b < MAX_BONES; b++) {
    const o = BONES_FLOAT_OFFSET + b * 16;
    state[o] = 1;
    state[o + 5] = 1;
    state[o + 10] = 1;
    state[o + 15] = 1;
  }
  return state;
}

/** Allocates an array of independent uniform states, one per program id. */
export function createUniformBank(programCount) {
  return Array.from({ length: programCount }, () => createProgramUniformState());
}

/** Writes a column-major 4x4 matrix from `f32[offset..offset+16]` into `state`; returns whether any float changed. */
export function writeUniformMat4At(state, slot, f32, offset) {
  const info = SLOT_LAYOUT[slot];
  if (!info || info.kind !== "mat4") {
    throw new CommandBufferError(`slot ${slot} is not a mat4 uniform`);
  }
  const dstOff = info.floatOffset;
  let changed = false;
  for (let k = 0; k < 16; k++) {
    const v = f32[offset + k];
    if (state[dstOff + k] !== v) {
      state[dstOff + k] = v;
      changed = true;
    }
  }
  return changed;
}

/** Writes a column-major 4x4 matrix into `state` for `slot`; returns whether any float changed. */
export function writeUniformMat4(state, slot, value) {
  return writeUniformMat4At(state, slot, value, 0);
}

/** Writes a 4-float vector from `f32[offset..offset+4]` into `state`; returns whether any float changed. */
export function writeUniformVec4At(state, slot, f32, offset) {
  const info = SLOT_LAYOUT[slot];
  if (!info || info.kind !== "vec4") {
    throw new CommandBufferError(`slot ${slot} is not a vec4 uniform`);
  }
  const d = info.floatOffset;
  const v0 = f32[offset];
  const v1 = f32[offset + 1];
  const v2 = f32[offset + 2];
  const v3 = f32[offset + 3];
  if (state[d] === v0 && state[d + 1] === v1 && state[d + 2] === v2 && state[d + 3] === v3) {
    return false;
  }
  state[d] = v0;
  state[d + 1] = v1;
  state[d + 2] = v2;
  state[d + 3] = v3;
  return true;
}

/** Writes a 4-float vector into `state` for `slot`; returns whether any float changed. */
export function writeUniformVec4(state, slot, value) {
  return writeUniformVec4At(state, slot, value, 0);
}

/** Writes a scalar float into `state` for `slot`; returns whether the value changed. */
export function writeUniformF32(state, slot, value) {
  const info = SLOT_LAYOUT[slot];
  if (!info || info.kind !== "f32") {
    throw new CommandBufferError(`slot ${slot} is not a f32 uniform`);
  }
  if (state[info.floatOffset] === value) return false;
  state[info.floatOffset] = value;
  return true;
}

/** Writes packed lights from `f32[offset..offset+count*16]` and `lightCount`; returns whether anything changed. */
export function writeUniformLightsAt(state, count, f32, offset) {
  if (count < 0 || count > MAX_LIGHTS) {
    throw new CommandBufferError(`light count ${count} exceeds max ${MAX_LIGHTS}`);
  }
  let changed = state[META0_FLOAT_OFFSET] !== count;
  if (count > 0) {
    const n = count * LIGHT_STRIDE;
    for (let k = 0; k < n; k++) {
      const v = f32[offset + k];
      if (state[LIGHTS_FLOAT_OFFSET + k] !== v) {
        state[LIGHTS_FLOAT_OFFSET + k] = v;
        changed = true;
      }
    }
  }
  state[META0_FLOAT_OFFSET] = count;
  return changed;
}

/** Writes packed lights (`count * 16` floats) and `lightCount` into `state`; returns whether anything changed. */
export function writeUniformLights(state, count, value) {
  return writeUniformLightsAt(state, count, value, 0);
}

/** Writes packed per-light 8-band spectra from `f32[offset..offset+count*8]`, zeroing unused slots; returns whether anything changed. */
export function writeUniformLightSpectraAt(state, count, f32, offset) {
  if (count < 0 || count > MAX_LIGHTS) {
    throw new CommandBufferError(`light spectra count ${count} exceeds max ${MAX_LIGHTS}`);
  }
  const total = MAX_LIGHTS * LIGHT_SPECTRAL_STRIDE;
  const n = count * LIGHT_SPECTRAL_STRIDE;
  let changed = false;
  for (let k = 0; k < total; k++) {
    const v = k < n ? f32[offset + k] : 0;
    if (state[LIGHT_BANDS_FLOAT_OFFSET + k] !== v) {
      state[LIGHT_BANDS_FLOAT_OFFSET + k] = v;
      changed = true;
    }
  }
  return changed;
}

/** Writes packed per-light 8-band spectra (`count * 8` floats) into `state`; returns whether anything changed. */
export function writeUniformLightSpectra(state, count, value) {
  return writeUniformLightSpectraAt(state, count, value, 0);
}

/** Writes up to `MAX_BONES` column-major bone matrices from `f32[offset..offset+count*16]`, padding the rest with identity. */
export function writeUniformBonesAt(state, count, f32, offset) {
  const nBones = Math.max(0, Math.min(MAX_BONES, count | 0));
  const copyFloats = nBones * 16;
  let changed = false;
  for (let k = 0; k < copyFloats; k++) {
    const v = f32[offset + k];
    if (state[BONES_FLOAT_OFFSET + k] !== v) {
      state[BONES_FLOAT_OFFSET + k] = v;
      changed = true;
    }
  }
  for (let b = nBones; b < MAX_BONES; b++) {
    const o = BONES_FLOAT_OFFSET + b * 16;
    for (let k = 0; k < 16; k++) {
      const v = (k === 0 || k === 5 || k === 10 || k === 15) ? 1 : 0;
      if (state[o + k] !== v) {
        state[o + k] = v;
        changed = true;
      }
    }
  }
  return changed;
}

/** Writes packed bone matrices (`count * 16` floats) into `state`; returns whether anything changed. */
export function writeUniformBones(state, matrices) {
  const count = matrices ? Math.floor(matrices.length / 16) : 0;
  return writeUniformBonesAt(state, count, matrices ?? state, 0);
}

/** Copies the per-pass uniform slice and stamps target dimensions, viewport, and RT GI mode flag (`2.0` = active). */
export function stampPassUniformMeta(dst, dstFloatOffset, srcPassSlice, targetWidth, targetHeight, viewport, rtGiFlag = 1.0) {
  dst.set(srcPassSlice, dstFloatOffset);
  dst[dstFloatOffset + META0_FLOAT_OFFSET + 1] = targetWidth;
  dst[dstFloatOffset + META0_FLOAT_OFFSET + 2] = targetHeight;
  dst[dstFloatOffset + META0_FLOAT_OFFSET + 3] = viewport.y;
  dst[dstFloatOffset + META1_FLOAT_OFFSET + 0] = viewport.x;
  dst[dstFloatOffset + META1_FLOAT_OFFSET + 1] = viewport.width;
  dst[dstFloatOffset + META1_FLOAT_OFFSET + 2] = viewport.height;
  dst[dstFloatOffset + META1_FLOAT_OFFSET + 3] = rtGiFlag;
}

/** Copies only the compact 256-byte per-draw uniform block into the per-draw slab. */
export function stampDrawUniform(dst, dstFloatOffset, srcDrawSlice) {
  dst.set(srcDrawSlice, dstFloatOffset);
}

/** Stamps target dimensions, viewport metadata, and RT GI mode flag (`2.0` = active) into a combined uniform slice. */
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
