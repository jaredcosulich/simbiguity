import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { CommandBufferError, LIGHT_STRIDE, UNIFORMS } from "./command-decode.js";
import {
  LIGHTS_FLOAT_OFFSET,
  META0_FLOAT_OFFSET,
  META1_FLOAT_OFFSET,
  SLOT_LAYOUT,
  UNIFORM_ALIGN_BYTES,
  UNIFORM_RAW_BYTES,
  UNIFORM_STRIDE_BYTES,
  UNIFORM_STRIDE_FLOATS,
  WGSL_UNIFORMS_PREAMBLE,
  buildWgslUniformsPreamble,
  createProgramUniformState,
  createUniformBank,
  stampUniformMeta,
  writeUniformF32,
  writeUniformLights,
  writeUniformMat4,
  writeUniformVec4,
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
