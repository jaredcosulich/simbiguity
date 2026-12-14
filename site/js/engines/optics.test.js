import assert from "node:assert/strict";
import { describe, test } from "node:test";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  decodeDepthProfile,
  decodePoolEval,
  opticsFromExports,
} from "./optics.js";

function makeFakeOpticsExports(overrides = {}) {
  const buffer = new ArrayBuffer(4096);
  const exports = {
    memory: { buffer },
  };
  for (const name of EXPORTS) {
    exports[name] = () => 0;
  }
  exports.optics_abi_version = () => ABI_VERSION;
  exports.optics_pool_new = () => 1;
  exports.optics_fresnel_transmittance = (cosI) => (cosI > 0 ? 0.9796 : 0);
  return Object.assign(exports, overrides);
}

describe("decodePoolEval", () => {
  // Verifies decodePoolEval maps the 12-float bridge layout into named pool metrics
  test("decodes all twelve f64 pool metrics in order", () => {
    const raw = Float64Array.from([
      128, 128, 0.946, 0.9796, 1.0, 3.25, 3.63, 3.55, 3.55, 1.25, 1.0, 0.015,
    ]);
    const m = decodePoolEval(raw);
    assert.equal(m.nx, 128);
    assert.equal(m.ny, 128);
    assert.equal(m.flatIrradiance, 0.946);
    assert.equal(m.transmittance, 0.9796);
    assert.equal(m.meanRatio, 1.0);
    assert.equal(m.peakRatio, 3.25);
    assert.equal(m.incidentPower, 3.63);
    assert.equal(m.transmittedPower, 3.55);
    assert.equal(m.totalFloorPower, 3.55);
    assert.equal(m.time, 1.25);
    assert.equal(m.lensFocalDepth, 1.0);
    assert.equal(m.surfaceMaxAbs, 0.015);
  });
});

describe("decodeDepthProfile", () => {
  // Verifies decodeDepthProfile pairs alternating depth and peakRatio samples
  test("decodes paired depth and peakRatio floats and handles empty input", () => {
    assert.deepEqual(decodeDepthProfile(Float64Array.from([])), []);
    const pts = decodeDepthProfile(Float64Array.from([0.25, 1.1, 1.0, 5.4, 2.5, 1.3]));
    assert.deepEqual(pts, [
      { depth: 0.25, peakRatio: 1.1 },
      { depth: 1.0, peakRatio: 5.4 },
      { depth: 2.5, peakRatio: 1.3 },
    ]);
  });
});

describe("opticsFromExports", () => {
  // Verifies CausticPool delegates lifecycle, eval, depthProfile, and fresnelTransmittance calls
  test("wraps CausticPool methods and splits surface and floor RGBA views", () => {
    const calls = [];
    const exports = makeFakeOpticsExports({
      optics_pool_calm: (h) => { calls.push(["calm", h]); return 0; },
      optics_pool_add_source: (h, x, y, f, a) => { calls.push(["addSource", h, x, y, f, a]); return 0; },
      optics_pool_drop: (h, x, y, r, a) => { calls.push(["drop", h, x, y, r, a]); return 0; },
      optics_pool_step: (h, n) => { calls.push(["step", h, n]); return 0; },
      optics_pool_set_lens: (h, r, ap) => { calls.push(["setLens", h, r, ap]); return 0; },
      optics_pool_free: (h) => { calls.push(["free", h]); return 0; },
      optics_pool_eval: () => {
        const f64 = new Float64Array(exports.memory.buffer, 64, 12);
        f64.set([2, 2, 0.98, 0.9796, 1.0, 2.1, 4.0, 3.92, 3.92, 0.5, 1.0, 0.01]);
        const rgba = new Uint8Array(exports.memory.buffer, 512, 32);
        rgba.fill(10, 0, 16);
        rgba.fill(200, 16, 32);
        return 0;
      },
      optics_out_ptr: () => 64,
      optics_out_len: () => 12,
      optics_rgba_ptr: () => 512,
      optics_rgba_len: () => 32,
      optics_pool_depth_profile: () => {
        const f64 = new Float64Array(exports.memory.buffer, 256, 4);
        f64.set([0.5, 1.5, 1.0, 4.2]);
        return 0;
      },
    });

    const api = opticsFromExports(exports);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.fresnelTransmittance(1.0), 0.9796);

    const pool = new api.CausticPool(2, 2, 0.015);
    pool.calm();
    pool.addSource(0.2, 0.3, 1.2, 0.01);
    pool.drop(0.5, 0.5, 0.1, 0.02);
    pool.step(5);
    pool.setLens(0.25, 0.08);
    const ev = pool.eval({ sunAltDeg: 80, sunAzDeg: 20, depth: 1.0, nWater: 1.333 });
    assert.equal(ev.metrics.nx, 2);
    assert.equal(ev.metrics.peakRatio, 2.1);
    assert.equal(ev.surfaceRgba.length, 16);
    assert.equal(ev.floorRgba.length, 16);
    assert.equal(ev.surfaceRgba[0], 10);
    assert.equal(ev.floorRgba[0], 200);

    exports.optics_out_ptr = () => 256;
    exports.optics_out_len = () => 4;
    const profile = pool.depthProfile({ samples: 2 });
    assert.deepEqual(profile, [
      { depth: 0.5, peakRatio: 1.5 },
      { depth: 1.0, peakRatio: 4.2 },
    ]);

    pool.free();
    pool.free(); // second free is a no-op
    assert.equal(calls.filter(([name]) => name === "free").length, 1);
  });

  // Verifies CausticPool constructor throws bridge lastError when allocation returns handle 0
  test("surfaces bridge last error when pool creation fails", () => {
    const msg = new TextEncoder().encode("invalid pool dimensions");
    const exports = makeFakeOpticsExports({
      optics_pool_new: () => 0,
      optics_last_error_ptr: () => 32,
      optics_last_error_len: () => msg.length,
    });
    new Uint8Array(exports.memory.buffer, 32, msg.length).set(msg);
    const api = opticsFromExports(exports);
    assert.throws(() => new api.CausticPool(1, 1, 0.01), /invalid pool dimensions/);
  });
});
