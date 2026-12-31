import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { CommandBufferError, LIGHT_SPECTRAL_STRIDE, LIGHT_STRIDE, UNIFORMS } from "./command-decode.js";
import {
  BONES_FLOAT_OFFSET,
  DRAW_UNIFORM_BANK_OFFSET,
  DRAW_UNIFORM_RAW_BYTES,
  DRAW_UNIFORM_STRIDE_BYTES,
  DRAW_UNIFORM_STRIDE_FLOATS,
  LIGHT_BANDS_FLOAT_OFFSET,
  LIGHTS_FLOAT_OFFSET,
  MAX_BONES,
  META0_FLOAT_OFFSET,
  META1_FLOAT_OFFSET,
  PASS_UNIFORM_RAW_BYTES,
  PASS_UNIFORM_STRIDE_BYTES,
  PASS_UNIFORM_STRIDE_FLOATS,
  SLOT_LAYOUT,
  UNIFORM_ALIGN_BYTES,
  UNIFORM_RAW_BYTES,
  UNIFORM_STRIDE_BYTES,
  UNIFORM_STRIDE_FLOATS,
  WGSL_UNIFORMS_PREAMBLE,
  buildWgslUniformsPreamble,
  createProgramUniformState,
  createUniformBank,
  isDrawUniformSlot,
  stampDrawUniform,
  stampPassUniformMeta,
  stampUniformMeta,
  writeUniformBones,
  writeUniformBonesAt,
  writeUniformF32,
  writeUniformLightSpectra,
  writeUniformLightSpectraAt,
  writeUniformLights,
  writeUniformLightsAt,
  writeUniformMat4,
  writeUniformMat4At,
  writeUniformVec4,
  writeUniformVec4At,
} from "./wgpu-uniforms.js";

describe("wgpu-uniforms layout", () => {
  // Verifies every UNIFORMS slot maps to a valid offset and stride is 256-byte aligned for dynamic offsets.
  it("maps every uniform slot with 256-byte dynamic stride alignment", () => {
    assert.equal(SLOT_LAYOUT.length, UNIFORMS.length);
    assert.equal(UNIFORM_STRIDE_BYTES % UNIFORM_ALIGN_BYTES, 0);
    assert.ok(UNIFORM_STRIDE_BYTES >= UNIFORM_RAW_BYTES);
    assert.equal(UNIFORM_STRIDE_FLOATS * 4, UNIFORM_STRIDE_BYTES);
    assert.equal(SLOT_LAYOUT[0].kind, "mat4");
    assert.equal(SLOT_LAYOUT[14].kind, "mat4");
    assert.equal(SLOT_LAYOUT[17].floatOffset, SLOT_LAYOUT[14].floatOffset + 48);
    assert.equal(SLOT_LAYOUT[18].kind, "vec4");
    assert.equal(SLOT_LAYOUT[21].floatOffset, SLOT_LAYOUT[18].floatOffset + 12);
    assert.equal(SLOT_LAYOUT[9].kind, "f32");
    assert.equal(SLOT_LAYOUT[101].kind, "vec4");
  });

  // Verifies buildWgslUniformsPreamble emits the Uniforms struct, Group 0 bindings, and parity helper functions.
  it("generates WGSL preamble matching layout fields and helper functions", () => {
    const src = buildWgslUniformsPreamble();
    assert.equal(src, WGSL_UNIFORMS_PREAMBLE);
    assert.match(src, /struct Uniforms \{/);
    assert.match(src, /u_viewProj: mat4x4<f32>,/);
    assert.match(src, /u_shadowMat: array<mat4x4<f32>, 4>,/);
    assert.match(src, /u_shadowParams: array<vec4<f32>, 4>,/);
    assert.match(src, /u_lights: array<vec4<f32>, 32>,/);
    assert.match(src, /@group\(0\) @binding\(0\) var<uniform> u: Uniforms;/);
    assert.match(src, /fn gl_clip_to_wgpu/);
    assert.match(src, /fn gl_frag_coord/);
  });
});

describe("wgpu-uniforms writers", () => {
  // Verifies mat4, vec4, f32, and lights writers populate exact float offsets and reject mismatched slot types.
  it("writes mat4 vec4 f32 and lights into program state and rejects wrong types", () => {
    const bank = createUniformBank(4);
    assert.equal(bank.length, 4);
    const state = bank[2];
    const m = Float32Array.from({ length: 16 }, (_, i) => i + 1);
    writeUniformMat4(state, 0, m);
    assert.deepEqual(Array.from(state.subarray(SLOT_LAYOUT[0].floatOffset, SLOT_LAYOUT[0].floatOffset + 16)), Array.from(m));

    const v = new Float32Array([0.25, 0.5, 0.75, 1.0]);
    writeUniformVec4(state, 2, v);
    assert.deepEqual(Array.from(state.subarray(SLOT_LAYOUT[2].floatOffset, SLOT_LAYOUT[2].floatOffset + 4)), [0.25, 0.5, 0.75, 1.0]);

    writeUniformF32(state, 9, 42.5);
    assert.equal(state[SLOT_LAYOUT[9].floatOffset], 42.5);

    const lights = Float32Array.from({ length: LIGHT_STRIDE * 2 }, (_, i) => i * 0.5);
    writeUniformLights(state, 2, lights);
    assert.equal(state[META0_FLOAT_OFFSET], 2);
    assert.equal(state[LIGHTS_FLOAT_OFFSET + 17], 8.5);

    assert.throws(() => writeUniformMat4(state, 2, m), CommandBufferError);
    assert.throws(() => writeUniformVec4(state, 0, v), CommandBufferError);
    assert.throws(() => writeUniformF32(state, 2, 1), CommandBufferError);
    assert.throws(() => writeUniformLights(state, 9, lights), CommandBufferError);
  });

  // Verifies stampUniformMeta copies program state and writes target size and viewport rectangle without mutating source.
  it("stamps target dimensions and viewport into slab slice without mutating source state", () => {
    const src = createProgramUniformState();
    writeUniformF32(src, 9, 3.5);
    writeUniformLights(src, 3, new Float32Array(LIGHT_STRIDE * 3));
    const slab = new Float32Array(UNIFORM_STRIDE_FLOATS * 2);
    stampUniformMeta(slab, UNIFORM_STRIDE_FLOATS, src, 1280, 800, { x: 10, y: 20, width: 640, height: 400 });
    assert.equal(slab[UNIFORM_STRIDE_FLOATS + SLOT_LAYOUT[9].floatOffset], 3.5);
    assert.equal(slab[UNIFORM_STRIDE_FLOATS + META0_FLOAT_OFFSET + 0], 3);
    assert.equal(slab[UNIFORM_STRIDE_FLOATS + META0_FLOAT_OFFSET + 1], 1280);
    assert.equal(slab[UNIFORM_STRIDE_FLOATS + META0_FLOAT_OFFSET + 2], 800);
    assert.equal(slab[UNIFORM_STRIDE_FLOATS + META0_FLOAT_OFFSET + 3], 20);
    assert.equal(slab[UNIFORM_STRIDE_FLOATS + META1_FLOAT_OFFSET + 0], 10);
    assert.equal(slab[UNIFORM_STRIDE_FLOATS + META1_FLOAT_OFFSET + 1], 640);
    assert.equal(slab[UNIFORM_STRIDE_FLOATS + META1_FLOAT_OFFSET + 2], 400);
    assert.equal(src[META0_FLOAT_OFFSET + 1], 0);
  });
});

describe("wgpu-uniforms split pass and draw blocks", () => {
  // Verifies pass and draw uniform blocks are 256-byte aligned and preamble binds both group 0 slots.
  it("aligns split pass and draw blocks to 256 bytes and declares DrawUniforms at binding 5", () => {
    assert.equal(PASS_UNIFORM_STRIDE_BYTES % UNIFORM_ALIGN_BYTES, 0);
    assert.equal(DRAW_UNIFORM_STRIDE_BYTES, UNIFORM_ALIGN_BYTES);
    assert.ok(PASS_UNIFORM_STRIDE_BYTES >= PASS_UNIFORM_RAW_BYTES);
    assert.ok(DRAW_UNIFORM_STRIDE_BYTES >= DRAW_UNIFORM_RAW_BYTES);
    assert.equal(DRAW_UNIFORM_BANK_OFFSET, PASS_UNIFORM_STRIDE_FLOATS);
    assert.equal(PASS_UNIFORM_STRIDE_BYTES + DRAW_UNIFORM_STRIDE_BYTES, UNIFORM_STRIDE_BYTES);
    assert.match(WGSL_UNIFORMS_PREAMBLE, /struct DrawUniforms \{/);
    assert.match(WGSL_UNIFORMS_PREAMBLE, /@group\(0\) @binding\(5\) var<uniform> ud: DrawUniforms;/);
    assert.equal(isDrawUniformSlot(1), true);
    assert.equal(isDrawUniformSlot(2), true);
    assert.equal(isDrawUniformSlot(6), true);
    assert.equal(isDrawUniformSlot(0), false);
    assert.equal(isDrawUniformSlot(9), false);
    assert.equal(isDrawUniformSlot(-1), false);
    assert.equal(isDrawUniformSlot(999), false);
  });

  // Verifies offset-based writers return true only on change, write exact offsets, and reject mismatched slot types.
  it("writes mat4 vec4 and lights from offsets and reports whether values changed", () => {
    const state = createProgramUniformState();
    const buf = new Float32Array(40);
    for (let i = 0; i < 16; i++) buf[4 + i] = i + 2;

    assert.equal(writeUniformMat4At(state, 1, buf, 4), true);
    assert.equal(writeUniformMat4At(state, 1, buf, 4), false);
    buf[4] = 99;
    assert.equal(writeUniformMat4At(state, 1, buf, 4), true);
    assert.throws(() => writeUniformMat4At(state, 2, buf, 4), CommandBufferError);

    buf[20] = 0.1; buf[21] = 0.2; buf[22] = 0.3; buf[23] = 0.4;
    assert.equal(writeUniformVec4At(state, 2, buf, 20), true);
    assert.equal(writeUniformVec4At(state, 2, buf, 20), false);
    buf[23] = 0.9;
    assert.equal(writeUniformVec4At(state, 2, buf, 20), true);
    assert.throws(() => writeUniformVec4At(state, 0, buf, 20), CommandBufferError);

    const lightsBuf = new Float32Array(LIGHT_STRIDE + 3);
    lightsBuf[3] = 7.5;
    assert.equal(writeUniformLightsAt(state, 1, lightsBuf, 3), true);
    assert.equal(writeUniformLightsAt(state, 1, lightsBuf, 3), false);
    lightsBuf[3] = 8.5;
    assert.equal(writeUniformLightsAt(state, 1, lightsBuf, 3), true);
    assert.equal(writeUniformLightsAt(state, 0, lightsBuf, 3), true);
    assert.equal(writeUniformLightsAt(state, 0, lightsBuf, 3), false);
    assert.throws(() => writeUniformLightsAt(state, 9, lightsBuf, 0), CommandBufferError);
    assert.throws(() => writeUniformLightsAt(state, -1, lightsBuf, 0), CommandBufferError);
  });

  // Verifies stampPassUniformMeta and stampDrawUniform populate independent slabs without mutating source state.
  it("stamps pass metadata and compact draw slice into separate slabs", () => {
    const bank = createProgramUniformState();
    writeUniformF32(bank, 9, 2.25);
    writeUniformVec4(bank, 2, new Float32Array([0.5, 0.25, 0.75, 1.0]));

    const passSlab = new Float32Array(PASS_UNIFORM_STRIDE_FLOATS * 2);
    const drawSlab = new Float32Array(DRAW_UNIFORM_STRIDE_FLOATS * 2);
    stampPassUniformMeta(
      passSlab,
      PASS_UNIFORM_STRIDE_FLOATS,
      bank.subarray(0, PASS_UNIFORM_STRIDE_FLOATS),
      640,
      400,
      { x: 4, y: 8, width: 320, height: 200 },
      2.0,
    );
    stampDrawUniform(
      drawSlab,
      DRAW_UNIFORM_STRIDE_FLOATS,
      bank.subarray(DRAW_UNIFORM_BANK_OFFSET, DRAW_UNIFORM_BANK_OFFSET + DRAW_UNIFORM_STRIDE_FLOATS),
    );

    assert.equal(passSlab[PASS_UNIFORM_STRIDE_FLOATS + SLOT_LAYOUT[9].localFloatOffset], 2.25);
    assert.equal(passSlab[PASS_UNIFORM_STRIDE_FLOATS + META0_FLOAT_OFFSET + 1], 640);
    assert.equal(passSlab[PASS_UNIFORM_STRIDE_FLOATS + META0_FLOAT_OFFSET + 2], 400);
    assert.equal(passSlab[PASS_UNIFORM_STRIDE_FLOATS + META1_FLOAT_OFFSET + 3], 2.0);
    assert.equal(bank[META0_FLOAT_OFFSET + 1], 0);

    const colOff = DRAW_UNIFORM_STRIDE_FLOATS + SLOT_LAYOUT[2].localFloatOffset;
    assert.deepEqual(Array.from(drawSlab.subarray(colOff, colOff + 4)), [0.5, 0.25, 0.75, 1.0]);
  });

  // Verifies bone palette defaults to identity matrices, writes posed matrices, and pads remaining slots back to identity.
  it("writes bone palette matrices and pads unused slots with identity", () => {
    const state = createProgramUniformState();
    assert.equal(state[BONES_FLOAT_OFFSET + 0], 1);
    assert.equal(state[BONES_FLOAT_OFFSET + 5], 1);
    assert.equal(state[BONES_FLOAT_OFFSET + (MAX_BONES - 1) * 16 + 15], 1);

    const posed = new Float32Array(32);
    posed[0] = 2; posed[5] = 2; posed[10] = 2; posed[15] = 1;
    posed[16] = 3; posed[21] = 3; posed[26] = 3; posed[31] = 1;

    assert.equal(writeUniformBones(state, posed), true);
    assert.equal(writeUniformBones(state, posed), false);
    assert.equal(state[BONES_FLOAT_OFFSET + 0], 2);
    assert.equal(state[BONES_FLOAT_OFFSET + 16], 3);
    assert.equal(state[BONES_FLOAT_OFFSET + 32], 1);

    assert.equal(writeUniformBonesAt(state, 1, posed, 0), true);
    assert.equal(state[BONES_FLOAT_OFFSET + 16], 1);
    assert.equal(writeUniformBones(state, null), true);
    assert.equal(state[BONES_FLOAT_OFFSET + 0], 1);
  });

  // Verifies per-light 8-band spectra writer populates u_lightBands, zeroes unused slots,
  // reports dirty state accurately, and keeps DrawUniforms strictly 256 bytes.
  it("writes light spectra with zero padding and keeps draw uniform stride at 256 bytes", () => {
    assert.equal(DRAW_UNIFORM_STRIDE_BYTES, 256);
    assert.equal(isDrawUniformSlot(128), false);
    assert.equal(isDrawUniformSlot(129), false);
    assert.match(WGSL_UNIFORMS_PREAMBLE, /u_lightBands: array<vec4<f32>, 16>,/);
    assert.match(WGSL_UNIFORMS_PREAMBLE, /u_spectralLo: vec4<f32>,/);
    assert.match(WGSL_UNIFORMS_PREAMBLE, /u_spectralHi: vec4<f32>,/);

    const state = createProgramUniformState();
    const spec = Float32Array.from({ length: LIGHT_SPECTRAL_STRIDE * 2 }, (_, i) => (i + 1) * 0.25);
    assert.equal(writeUniformLightSpectra(state, 2, spec), true);
    assert.equal(writeUniformLightSpectra(state, 2, spec), false);
    assert.equal(state[LIGHT_BANDS_FLOAT_OFFSET + 0], 0.25);
    assert.equal(state[LIGHT_BANDS_FLOAT_OFFSET + 15], 4.0);
    assert.equal(state[LIGHT_BANDS_FLOAT_OFFSET + 16], 0);

    // Shrinking count zeroes the vacated second light slot.
    assert.equal(writeUniformLightSpectraAt(state, 1, spec, 0), true);
    assert.equal(state[LIGHT_BANDS_FLOAT_OFFSET + 8], 0);
    assert.equal(writeUniformLightSpectraAt(state, 1, spec, 0), false);

    assert.throws(() => writeUniformLightSpectra(state, 9, spec), CommandBufferError);
    assert.throws(() => writeUniformLightSpectraAt(state, -1, spec, 0), CommandBufferError);
  });
});
