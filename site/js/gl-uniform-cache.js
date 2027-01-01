// gl-uniform-cache.js — per-program WebGL2 uniform value cache eliminating
// redundant `gl.uniform*` driver calls across draws with zero per-draw
// allocations.

import {
  F32_UNIFORM_SLOTS,
  LIGHT_SPECTRAL_STRIDE,
  LIGHT_STRIDE,
  MAT4_UNIFORM_SLOTS,
  MAX_LIGHTS,
  UNIFORMS,
} from "./command-decode.js";

const GL_MAT4_SLOTS = new Set(MAT4_UNIFORM_SLOTS);
const GL_F32_SLOTS = new Set(F32_UNIFORM_SLOTS);

const GL_SLOT_OFFSET = new Int32Array(UNIFORMS.length);
const GL_SLOT_WIDTH = new Uint8Array(UNIFORMS.length);
let glCacheCursor = 0;
for (let s = 0; s < UNIFORMS.length; s++) {
  GL_SLOT_OFFSET[s] = glCacheCursor;
  const w = GL_MAT4_SLOTS.has(s) ? 16 : (GL_F32_SLOTS.has(s) ? 1 : 4);
  GL_SLOT_WIDTH[s] = w;
  glCacheCursor += w;
}
const GL_LIGHTS_OFFSET = glCacheCursor;
const GL_LIGHT_COUNT_OFFSET = GL_LIGHTS_OFFSET + MAX_LIGHTS * LIGHT_STRIDE;
const GL_LIGHT_BANDS_OFFSET = GL_LIGHT_COUNT_OFFSET + 1;
const GL_UNIFORM_CACHE_FLOATS = GL_LIGHT_BANDS_OFFSET + MAX_LIGHTS * LIGHT_SPECTRAL_STRIDE;
const GL_LIGHTS_VALID_IDX = UNIFORMS.length;
const GL_LIGHT_BANDS_VALID_IDX = UNIFORMS.length + 1;

/** Allocates per-program cached uniform storage and pre-sliced typed views (zero per-draw allocations). */
export function createProgramUniformCache(loc) {
  const uVals = new Float32Array(GL_UNIFORM_CACHE_FLOATS);
  const uValid = new Uint8Array(UNIFORMS.length + 2);
  const uViews = new Array(UNIFORMS.length);
  for (let s = 0; s < UNIFORMS.length; s++) {
    const w = GL_SLOT_WIDTH[s];
    uViews[s] = (loc && loc[s] && w > 1) ? uVals.subarray(GL_SLOT_OFFSET[s], GL_SLOT_OFFSET[s] + w) : null;
  }
  const lightsViews = new Array(MAX_LIGHTS + 1);
  lightsViews[0] = null;
  for (let c = 1; c <= MAX_LIGHTS; c++) {
    lightsViews[c] = uVals.subarray(GL_LIGHTS_OFFSET, GL_LIGHTS_OFFSET + c * LIGHT_STRIDE);
  }
  const lightBandsView = uVals.subarray(
    GL_LIGHT_BANDS_OFFSET,
    GL_LIGHT_BANDS_OFFSET + MAX_LIGHTS * LIGHT_SPECTRAL_STRIDE,
  );
  return { uVals, uValid, uViews, lightsViews, lightBandsView };
}

function ensureProgramUniformCache(entry) {
  if (!entry.uVals) {
    Object.assign(entry, createProgramUniformCache(entry.loc));
  }
}

/** Uploads a mat4 uniform from `f32[offset..offset+16]` only when the value differs from the program's cache. */
export function setCachedUniformMat4At(gl, entry, slot, f32, offset) {
  const loc = entry.loc[slot];
  if (!loc) return false;
  ensureProgramUniformCache(entry);
  const off = GL_SLOT_OFFSET[slot];
  const vals = entry.uVals;
  const valid = entry.uValid;
  if (valid[slot]) {
    let same = true;
    for (let k = 0; k < 16; k++) {
      if (vals[off + k] !== f32[offset + k]) {
        same = false;
        break;
      }
    }
    if (same) return false;
  }
  for (let k = 0; k < 16; k++) vals[off + k] = f32[offset + k];
  valid[slot] = 1;
  let view = entry.uViews[slot];
  if (!view) {
    view = vals.subarray(off, off + 16);
    entry.uViews[slot] = view;
  }
  gl.uniformMatrix4fv(loc, false, view);
  return true;
}

/** Uploads a vec4 uniform from `f32[offset..offset+4]` only when the value differs from the program's cache. */
export function setCachedUniformVec4At(gl, entry, slot, f32, offset) {
  const loc = entry.loc[slot];
  if (!loc) return false;
  ensureProgramUniformCache(entry);
  const off = GL_SLOT_OFFSET[slot];
  const vals = entry.uVals;
  const valid = entry.uValid;
  const v0 = f32[offset];
  const v1 = f32[offset + 1];
  const v2 = f32[offset + 2];
  const v3 = f32[offset + 3];
  if (
    valid[slot] &&
    vals[off] === v0 &&
    vals[off + 1] === v1 &&
    vals[off + 2] === v2 &&
    vals[off + 3] === v3
  ) {
    return false;
  }
  vals[off] = v0;
  vals[off + 1] = v1;
  vals[off + 2] = v2;
  vals[off + 3] = v3;
  valid[slot] = 1;
  let view = entry.uViews[slot];
  if (!view) {
    view = vals.subarray(off, off + 4);
    entry.uViews[slot] = view;
  }
  gl.uniform4fv(loc, view);
  return true;
}

/** Uploads a scalar f32 uniform only when the value differs from the program's cache. */
export function setCachedUniformF32(gl, entry, slot, value) {
  const loc = entry.loc[slot];
  if (!loc) return false;
  ensureProgramUniformCache(entry);
  const off = GL_SLOT_OFFSET[slot];
  const vals = entry.uVals;
  const valid = entry.uValid;
  if (valid[slot] && vals[off] === value) return false;
  vals[off] = value;
  valid[slot] = 1;
  gl.uniform1f(loc, value);
  return true;
}

/** Uploads the packed PBR light array and count only when changed from the program's cache. */
export function setCachedUniformLightsAt(gl, entry, count, f32, offset) {
  if (!entry.lights && !entry.lightCount) return false;
  ensureProgramUniformCache(entry);
  const vals = entry.uVals;
  const valid = entry.uValid;
  const n = count * LIGHT_STRIDE;
  if (valid[GL_LIGHTS_VALID_IDX] && vals[GL_LIGHT_COUNT_OFFSET] === count) {
    let same = true;
    for (let k = 0; k < n; k++) {
      if (vals[GL_LIGHTS_OFFSET + k] !== f32[offset + k]) {
        same = false;
        break;
      }
    }
    if (same) return false;
  }
  for (let k = 0; k < n; k++) vals[GL_LIGHTS_OFFSET + k] = f32[offset + k];
  vals[GL_LIGHT_COUNT_OFFSET] = count;
  valid[GL_LIGHTS_VALID_IDX] = 1;
  if (count > 0 && entry.lights) gl.uniform4fv(entry.lights, entry.lightsViews[count]);
  if (entry.lightCount) gl.uniform1i(entry.lightCount, count);
  return true;
}

/** Uploads the packed per-light 8-band spectral array (`u_lightBands[16]`), zero-padding unused lights. */
export function setCachedUniformLightSpectraAt(gl, entry, count, f32, offset) {
  if (!entry.lightBands) return false;
  ensureProgramUniformCache(entry);
  const vals = entry.uVals;
  const valid = entry.uValid;
  const total = MAX_LIGHTS * LIGHT_SPECTRAL_STRIDE;
  const n = Math.min(count, MAX_LIGHTS) * LIGHT_SPECTRAL_STRIDE;
  if (valid[GL_LIGHT_BANDS_VALID_IDX]) {
    let same = true;
    for (let k = 0; k < total; k++) {
      const next = k < n ? f32[offset + k] : 0;
      if (vals[GL_LIGHT_BANDS_OFFSET + k] !== next) {
        same = false;
        break;
      }
    }
    if (same) return false;
  }
  for (let k = 0; k < total; k++) {
    vals[GL_LIGHT_BANDS_OFFSET + k] = k < n ? f32[offset + k] : 0;
  }
  valid[GL_LIGHT_BANDS_VALID_IDX] = 1;
  gl.uniform4fv(entry.lightBands, entry.lightBandsView);
  return true;
}
