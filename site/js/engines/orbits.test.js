import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  INTEGRATORS,
  loadOrbits,
  orbitsFromExports,
  PRESETS,
  SCALES,
  TARGETS,
} from "./orbits.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const w = { memory: { buffer: new ArrayBuffer(1024) } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.orbits_abi_version = () => version;
  w.orbits_new = (presetCode, seed) => presetCode * 100 + seed + 1;
  w.orbits_fingerprint = () => 12345n;
  w.orbits_mesh_version = () => 3;
  return Object.assign(w, overrides);
}

describe("orbitsFromExports", () => {
  // Validates ABI metadata, enum maps, and scene handle construction over fake exports.
  it("checks ABI contract and constructs an OrbitsScene handle", () => {
    assert.equal(ENGINE, "orbits");
    assert.equal(ABI_VERSION, 1);
    assert.equal(PRESETS.inner, 0);
    assert.equal(PRESETS.showdown, 4);
    assert.equal(PRESETS.kozai, 5);
    assert.equal(SCALES.true, 1);
    assert.equal(INTEGRATORS["wisdom-holman"], 2);
    assert.equal(TARGETS.mars, 0);
    assert.ok(EXPORTS.includes("orbits_abi_version"));
    assert.ok(EXPORTS.includes("orbits_fingerprint"));
    assert.ok(EXPORTS.includes("orbits_set_kozai_inclination"));

    const api = orbitsFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "orbits");
    assert.equal(api.bridge.abiVersion, 1);

    const sim = api.scene("hohmann", 42);
    assert.equal(sim.handle, 143);
    assert.equal(sim.fingerprint(), 12345n);
    assert.equal(sim.meshVersion(), 3);
    assert.equal(sim.setScaleMode("true"), 0);
    assert.equal(sim.setIntegrator("rk4"), 0);
    assert.equal(sim.launchHohmann("venus"), 0);
    assert.equal(sim.addTrojans(48), 0);
    assert.equal(sim.setKozaiInclination(50), 0);
    sim.free();
  });

  // Rejects mismatched ABI version with BridgeVersionError before running exports.
  it("refuses an unsupported orbits ABI version", () => {
    assert.throws(() => orbitsFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("loadOrbits", () => {
  // Rejects an empty WebAssembly module lacking orbits_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not an orbits bridge", async () => {
    await assert.rejects(loadOrbits(EMPTY_WASM), BridgeVersionError);
  });
});
