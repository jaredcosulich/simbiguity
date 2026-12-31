import assert from "node:assert/strict";
import { describe, it } from "node:test";

import { LIGHT_SPECTRAL_STRIDE, LIGHT_STRIDE, UNIFORMS } from "./command-decode.js";
import {
  createProgramUniformCache,
  setCachedUniformF32,
  setCachedUniformLightSpectraAt,
  setCachedUniformLightsAt,
  setCachedUniformMat4At,
  setCachedUniformVec4At,
} from "./gl-uniform-cache.js";

function makeMockGl() {
  const calls = [];
  const gl = {
    uniformMatrix4fv(loc, transpose, view) {
      calls.push(["mat4", loc, transpose, Array.from(view)]);
    },
    uniform4fv(loc, view) {
      calls.push(["vec4", loc, Array.from(view)]);
    },
    uniform1f(loc, val) {
      calls.push(["f32", loc, val]);
    },
    uniform1i(loc, val) {
      calls.push(["i32", loc, val]);
    },
  };
  return { gl, calls };
}

function makeProgramEntry(activeSlots = [0, 1, 2, 6, 8, 9], withLights = true) {
  const loc = new Array(UNIFORMS.length).fill(null);
  for (const s of activeSlots) loc[s] = `loc:${UNIFORMS[s]}`;
  return {
    prog: { id: "prog" },
    loc,
    lights: withLights ? "loc:u_lights[0]" : null,
    lightCount: withLights ? "loc:u_lightCount" : null,
    ...createProgramUniformCache(loc),
  };
}

describe("createProgramUniformCache", () => {
  // Allocates flat backing storage and pre-slices views only for active vector and matrix slots.
  it("pre-slices views for active mat4 vec4 and light slots while skipping scalars and nulls", () => {
    const loc = new Array(UNIFORMS.length).fill(null);
    loc[0] = "loc:u_viewProj";
    loc[2] = "loc:u_color";
    loc[9] = "loc:u_exposure";
    const cache = createProgramUniformCache(loc);
    assert.ok(cache.uVals instanceof Float32Array);
    assert.ok(cache.uValid instanceof Uint8Array);
    assert.equal(cache.uViews[0].length, 16);
    assert.equal(cache.uViews[2].length, 4);
    assert.equal(cache.uViews[9], null);
    assert.equal(cache.uViews[1], null);
    assert.equal(cache.lightsViews[0], null);
    assert.equal(cache.lightsViews[1].length, LIGHT_STRIDE);
    assert.equal(cache.lightsViews[8].length, 8 * LIGHT_STRIDE);
  });

  // Handles null location arrays without throwing so uncached entries can lazily attach storage.
  it("tolerates null location array without failing", () => {
    const cache = createProgramUniformCache(null);
    assert.equal(cache.uViews.length, UNIFORMS.length);
    assert.ok(cache.uViews.every((v) => v === null));
  });
});

describe("setCachedUniformMat4At", () => {
  // Uploads a mat4 on first write, skips an identical repeat, and re-uploads when any lane changes.
  it("elides identical mat4 uploads and re-uploads on change", () => {
    const { gl, calls } = makeMockGl();
    const entry = makeProgramEntry([0, 1]);
    const buf = new Float32Array(20);
    for (let i = 0; i < 16; i++) buf[4 + i] = i + 1;

    assert.equal(setCachedUniformMat4At(gl, entry, 1, buf, 4), true);
    assert.equal(setCachedUniformMat4At(gl, entry, 1, buf, 4), false);
    assert.equal(calls.length, 1);
    assert.equal(calls[0][1], "loc:u_model");
    assert.deepEqual(calls[0][3], Array.from({ length: 16 }, (_, i) => i + 1));

    buf[4 + 15] = 99;
    assert.equal(setCachedUniformMat4At(gl, entry, 1, buf, 4), true);
    assert.equal(calls.length, 2);
    assert.equal(calls[1][3][15], 99);
  });

  // Returns false without calling GL when the uniform slot is inactive in the linked program.
  it("skips inactive mat4 locations and lazily initializes cache storage", () => {
    const { gl, calls } = makeMockGl();
    const loc = new Array(UNIFORMS.length).fill(null);
    loc[0] = "loc:u_viewProj";
    const bareEntry = { loc };
    const mat = Float32Array.from({ length: 16 }, (_, i) => i);

    assert.equal(setCachedUniformMat4At(gl, bareEntry, 1, mat, 0), false);
    assert.equal(calls.length, 0);
    assert.equal(setCachedUniformMat4At(gl, bareEntry, 0, mat, 0), true);
    assert.equal(setCachedUniformMat4At(gl, bareEntry, 0, mat, 0), false);
    assert.equal(calls.length, 1);
  });
});

describe("setCachedUniformVec4At", () => {
  // Uploads a vec4 on first write, elides identical repeats, and detects mutations in every lane.
  it("elides identical vec4 uploads and detects edits in any of the four lanes", () => {
    const { gl, calls } = makeMockGl();
    const entry = makeProgramEntry([2]);
    const buf = new Float32Array([0, 0, 1, 2, 3, 4]);

    assert.equal(setCachedUniformVec4At(gl, entry, 2, buf, 2), true);
    assert.equal(setCachedUniformVec4At(gl, entry, 2, buf, 2), false);
    assert.equal(calls.length, 1);

    for (let lane = 0; lane < 4; lane++) {
      buf[2 + lane] += 0.5;
      assert.equal(setCachedUniformVec4At(gl, entry, 2, buf, 2), true);
      assert.equal(setCachedUniformVec4At(gl, entry, 2, buf, 2), false);
    }
    assert.equal(calls.length, 5);
  });

  // Returns false without touching GL when the vec4 slot has no uniform location.
  it("skips inactive vec4 locations", () => {
    const { gl, calls } = makeMockGl();
    const entry = makeProgramEntry([0]);
    assert.equal(setCachedUniformVec4At(gl, entry, 2, new Float32Array(4), 0), false);
    assert.equal(calls.length, 0);
  });
});

describe("setCachedUniformF32", () => {
  // Uploads scalar uniforms on change, elides duplicate values including zero, and skips absent locations.
  it("elides repeated scalar uploads including initial zero and skips null slots", () => {
    const { gl, calls } = makeMockGl();
    const entry = makeProgramEntry([9]);

    assert.equal(setCachedUniformF32(gl, entry, 9, 0), true);
    assert.equal(setCachedUniformF32(gl, entry, 9, 0), false);
    assert.equal(setCachedUniformF32(gl, entry, 9, 2.5), true);
    assert.equal(setCachedUniformF32(gl, entry, 9, 2.5), false);
    assert.equal(setCachedUniformF32(gl, entry, 6, 1.0), false);
    assert.deepEqual(calls, [
      ["f32", "loc:u_exposure", 0],
      ["f32", "loc:u_exposure", 2.5],
    ]);
  });
});

describe("setCachedUniformLightsAt", () => {
  // Uploads packed lights and light count on first write, skips unchanged repeats, and updates on data or count edits.
  it("elides identical light arrays and detects count or light payload changes", () => {
    const { gl, calls } = makeMockGl();
    const entry = makeProgramEntry([], true);
    const data = new Float32Array(2 * LIGHT_STRIDE + 4);
    data[4] = 10;
    data[4 + LIGHT_STRIDE] = 20;

    assert.equal(setCachedUniformLightsAt(gl, entry, 2, data, 4), true);
    assert.equal(setCachedUniformLightsAt(gl, entry, 2, data, 4), false);
    assert.equal(calls.length, 2);
    assert.equal(calls[0][0], "vec4");
    assert.equal(calls[0][2].length, 2 * LIGHT_STRIDE);
    assert.deepEqual(calls[1], ["i32", "loc:u_lightCount", 2]);

    data[4 + 3] = 5;
    assert.equal(setCachedUniformLightsAt(gl, entry, 2, data, 4), true);
    assert.equal(calls.length, 4);

    assert.equal(setCachedUniformLightsAt(gl, entry, 0, data, 4), true);
    assert.equal(setCachedUniformLightsAt(gl, entry, 0, data, 4), false);
    assert.equal(calls.length, 5);
    assert.deepEqual(calls[4], ["i32", "loc:u_lightCount", 0]);
  });

  // Returns false when the program declares neither light array nor light count uniform.
  it("skips programs without light uniform locations", () => {
    const { gl, calls } = makeMockGl();
    const entry = makeProgramEntry([], false);
    assert.equal(setCachedUniformLightsAt(gl, entry, 1, new Float32Array(LIGHT_STRIDE), 0), false);
    assert.equal(calls.length, 0);
  });
});

describe("setCachedUniformLightSpectraAt", () => {
  // Uploads 64-float zero-padded light spectra, elides identical repeats, and detects edits or clearing.
  it("elides identical light spectra uploads and pads unused lights with zero", () => {
    const { gl, calls } = makeMockGl();
    const entry = { ...makeProgramEntry([], true), lightBands: "loc:u_lightBands" };
    const buf = new Float32Array(LIGHT_SPECTRAL_STRIDE + 2);
    buf.set([0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8], 2);

    assert.equal(setCachedUniformLightSpectraAt(gl, entry, 1, buf, 2), true);
    assert.equal(setCachedUniformLightSpectraAt(gl, entry, 1, buf, 2), false);
    assert.equal(calls.length, 1);
    assert.equal(calls[0][1], "loc:u_lightBands");
    assert.equal(calls[0][2].length, 64);
    assert.equal(calls[0][2][8], 0);

    buf[2] = 0.9;
    assert.equal(setCachedUniformLightSpectraAt(gl, entry, 1, buf, 2), true);
    assert.equal(setCachedUniformLightSpectraAt(gl, entry, 0, buf, 2), true);
    assert.equal(setCachedUniformLightSpectraAt(gl, entry, 0, buf, 2), false);
    assert.equal(calls.length, 3);

    const noLoc = { ...makeProgramEntry([], false), lightBands: null };
    assert.equal(setCachedUniformLightSpectraAt(gl, noLoc, 1, buf, 2), false);
  });
});
