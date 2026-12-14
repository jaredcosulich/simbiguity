import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  SCENE_CODES,
  decodeReadouts,
  riversFromExports,
  sceneCodeFor,
} from "./rivers.js";

function makeFakeRiversWasm({ ok = 1, errorMessage = "", width = 2, height = 2 } = {}) {
  const buffer = new ArrayBuffer(4096);
  const bytes = new Uint8Array(buffer);
  const errBytes = new TextEncoder().encode(errorMessage);
  bytes.set(errBytes, 0);

  const f64 = new Float64Array(buffer);
  // Place small 2x2 test arrays at clean 8-byte offsets.
  const bedOff = 32; // byte 256
  const depthOff = 40;
  const vxOff = 48;
  const vzOff = 56;
  const frOff = 64;
  const roOff = 72;
  f64.set([1.0, 0.8, 0.6, 0.4], bedOff);
  f64.set([0.5, 0.6, 0.7, 0.8], depthOff);
  f64.set([1.2, 1.4, 1.1, 1.3], vxOff);
  f64.set([0.1, -0.1, 0.0, 0.2], vzOff);
  f64.set([0.54, 0.58, 0.42, 0.46], frOff);
  f64.set([2.5, 0.8, 1.4, 0.58, 10.4, 1.0, 3.2, 0.03, 50.0, 0.45], roOff);

  const calls = [];
  const exports = {
    memory: { buffer },
    rivers_abi_version: () => ABI_VERSION,
    rivers_last_error_ptr: () => 0,
    rivers_last_error_len: () => errBytes.length,
    rivers_new: (...args) => {
      calls.push(["new", ...args]);
      return ok;
    },
    rivers_step: (...args) => {
      calls.push(["step", ...args]);
      return ok;
    },
    rivers_breach_dam: () => {
      calls.push(["breach"]);
      return ok;
    },
    rivers_set_rain: (r) => {
      calls.push(["rain", r]);
      return ok;
    },
    rivers_set_weir: (h) => {
      calls.push(["weir", h]);
      return ok;
    },
    rivers_set_manning: (n) => {
      calls.push(["manning", n]);
      return ok;
    },
    rivers_width: () => width,
    rivers_height: () => height,
    rivers_cell_size: () => 2.0,
    rivers_bed_ptr: () => bedOff * 8,
    rivers_depth_ptr: () => depthOff * 8,
    rivers_vx_ptr: () => vxOff * 8,
    rivers_vz_ptr: () => vzOff * 8,
    rivers_froude_ptr: () => frOff * 8,
    rivers_readouts_ptr: () => roOff * 8,
    rivers_readouts_len: () => 10,
  };
  return { exports, calls };
}

describe("rivers engine bridge", () => {
  // rivers metadata exposes the expected engine name, ABI version, and export list
  it("exposes expected metadata and ABI exports", () => {
    assert.equal(ENGINE, "rivers");
    assert.equal(ABI_VERSION, 1);
    assert.ok(EXPORTS.includes("rivers_abi_version"));
    assert.ok(EXPORTS.includes("rivers_new"));
    assert.ok(EXPORTS.includes("rivers_step"));
    assert.ok(EXPORTS.includes("rivers_breach_dam"));
    assert.ok(EXPORTS.includes("rivers_set_rain"));
    assert.ok(EXPORTS.includes("rivers_set_weir"));
    assert.ok(EXPORTS.includes("rivers_set_manning"));
  });

  // sceneCodeFor maps every valid preset name and integer code and rejects unknown names
  it("resolves scene names and rejects unknown scenes", () => {
    assert.equal(sceneCodeFor("valley"), SCENE_CODES.valley);
    assert.equal(sceneCodeFor("dam-break"), SCENE_CODES["dam-break"]);
    assert.equal(sceneCodeFor("weir"), SCENE_CODES.weir);
    assert.equal(sceneCodeFor("basin"), SCENE_CODES.basin);
    assert.equal(sceneCodeFor(2), 2);
    assert.throws(() => sceneCodeFor("glacier"), /unknown river scene/);
    assert.throws(() => sceneCodeFor(9), /unknown river scene/);
  });

  // decodeReadouts extracts all ten summary fields with safe defaults for short buffers
  it("decodes flat readout buffers with safe fallbacks", () => {
    const ro = decodeReadouts(new Float64Array([1.5, 2.0, 3.5, 1.8, 420.0, 0.75, 12.5, 0.045, 80, 1]));
    assert.equal(ro.time, 1.5);
    assert.equal(ro.maxDepth, 2.0);
    assert.equal(ro.maxSpeed, 3.5);
    assert.equal(ro.maxFroude, 1.8);
    assert.equal(ro.waterVolume, 420.0);
    assert.equal(ro.wetFraction, 0.75);
    assert.equal(ro.outletDischarge, 12.5);
    assert.equal(ro.manningN, 0.045);
    assert.equal(ro.rainMmHr, 80);
    assert.equal(ro.structureValue, 1);

    const empty = decodeReadouts(new Float64Array(0));
    assert.equal(empty.time, 0);
    assert.equal(empty.manningN, 0.03);
  });

  // riversFromExports forwards scene creation, stepping, and controls and decodes snapshots
  it("forwards controls and reads grid snapshots from linear memory", () => {
    const { exports, calls } = makeFakeRiversWasm();
    const api = riversFromExports(exports);

    const s0 = api.createScene({ scene: "dam-break", manningN: 0.045, rainMmHr: 25, damBroken: true, weirHeight: 0.5 });
    assert.equal(s0.width, 2);
    assert.equal(s0.height, 2);
    assert.equal(s0.cellSize, 2.0);
    assert.equal(s0.depth[3], 0.8);
    assert.equal(s0.readouts.maxFroude, 0.58);

    api.step(3, 0.05);
    api.breachDam();
    api.setRain(120);
    api.setWeir(0.6);
    api.setManning(0.013);

    assert.deepEqual(calls, [
      ["new", 1, 0.045, 25, 1, 0.5],
      ["step", 3, 0.05],
      ["breach"],
      ["rain", 120],
      ["weir", 0.6],
      ["manning", 0.013],
    ]);
  });

  // riversFromExports surfaces bridge errors whenever a WASM call returns 0
  it("throws bridge error message when WASM returns zero", () => {
    const { exports } = makeFakeRiversWasm({ ok: 0, errorMessage: "invalid Manning roughness" });
    const api = riversFromExports(exports);
    assert.throws(() => api.setManning(-0.5), /invalid Manning roughness/);
  });
});
