import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { granularApi } from "./granular.js";

function makeFakeExports(overrides = {}) {
  const mem = new WebAssembly.Memory({ initial: 1 });
  const errBytes = new TextEncoder().encode("bad granular handle");
  new Uint8Array(mem.buffer, 64, errBytes.length).set(errBytes);
  return {
    memory: mem,
    physics_last_error_ptr: () => 64,
    physics_last_error_len: () => errBytes.length,
    physics_granular_new: () => 1,
    physics_granular_preset: () => 0,
    physics_granular_set_material: () => 0,
    physics_granular_set_moisture: () => 0,
    physics_granular_walk: () => 0,
    physics_granular_reset: () => 0,
    physics_granular_seek: () => 0,
    physics_granular_frame: () => 1,
    physics_granular_pause: () => 0,
    physics_granular_orbit: () => 0,
    physics_granular_zoom: () => 0,
    physics_granular_idle: () => 1,
    physics_granular_mesh_count: () => 1,
    physics_granular_mesh_vertices_ptr: () => 128,
    physics_granular_mesh_vertices_len: () => 6,
    physics_granular_mesh_indices_ptr: () => 256,
    physics_granular_mesh_indices_len: () => 3,
    physics_granular_encode: () => 4,
    physics_granular_commands_ptr: () => 512,
    physics_granular_readout: (_h, i) => i * 2.0,
    physics_granular_hash_lo: () => 0x89abcdef,
    physics_granular_hash_hi: () => 0x01234567,
    physics_granular_free: () => 0,
    ...overrides,
  };
}

describe("granularApi", () => {
  // Wraps handle lifecycle, controls, meshes, encoding, readouts and 64-bit state hash assembly.
  it("wraps WASM exports and assembles 64-bit state hash", () => {
    const Granular = granularApi(makeFakeExports());
    const d = new Granular();
    d.preset("sand-pile");
    d.setMaterial("wet-sand");
    d.setMoisture(0.35);
    d.walk(0.5, -0.2);
    d.reset();
    d.seek(10);
    assert.equal(d.frame(1 / 60), 1);
    d.pause(true);
    d.orbit(0.1, 0.2);
    d.zoom(1.1);
    assert.equal(d.idle(320, 200), true);
    const meshes = d.meshes();
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].vertices.length, 6);
    assert.equal(meshes[0].indices.length, 3);
    assert.equal(d.encode(320, 200).length, 4);
    assert.equal(d.readouts().grains, 6.0);
    assert.equal(d.stateHash(), 0x0123456789abcdefn);
    d.free();
  });

  // Negative status codes decode the last error message from WASM linear memory and throw.
  it("throws decoded error message when WASM returns negative status", () => {
    const Granular = granularApi(makeFakeExports({
      physics_granular_preset: () => -2,
    }));
    const d = new Granular();
    assert.throws(() => d.preset("hourglass"), /Granular error: bad granular handle/);
  });
});
