import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { softBodiesApi } from "./softbodies.js";

function makeFakeExports(overrides = {}) {
  const mem = new WebAssembly.Memory({ initial: 1 });
  const errBytes = new TextEncoder().encode("bad handle");
  new Uint8Array(mem.buffer, 64, errBytes.length).set(errBytes);
  return {
    memory: mem,
    physics_last_error_ptr: () => 64,
    physics_last_error_len: () => errBytes.length,
    physics_softbody_new: () => 1,
    physics_softbody_preset: () => 0,
    physics_softbody_frame: () => 1,
    physics_softbody_pause: () => 0,
    physics_softbody_press: () => 0,
    physics_softbody_orbit: () => 0,
    physics_softbody_zoom: () => 0,
    physics_softbody_idle: () => 1,
    physics_softbody_mesh_count: () => 1,
    physics_softbody_mesh_vertices_ptr: () => 128,
    physics_softbody_mesh_vertices_len: () => 6,
    physics_softbody_mesh_indices_ptr: () => 256,
    physics_softbody_mesh_indices_len: () => 3,
    physics_softbody_encode: () => 4,
    physics_softbody_commands_ptr: () => 512,
    physics_softbody_readout: (_h, i) => i * 2.5,
    physics_softbody_hash_lo: () => 0x89abcdef,
    physics_softbody_hash_hi: () => 0x01234567,
    physics_softbody_free: () => 0,
    ...overrides,
  };
}

describe("softBodiesApi", () => {
  // Wraps handle lifecycle, meshes, encoding, readouts and 64-bit state hash assembly.
  it("wraps WASM exports and assembles 64-bit state hash", () => {
    const SoftBodies = softBodiesApi(makeFakeExports());
    const d = new SoftBodies();
    d.preset("wire");
    assert.equal(d.frame(1 / 60), 1);
    d.pause(true);
    d.press(false);
    d.orbit(0.1, 0.2);
    d.zoom(1.1);
    assert.equal(d.idle(320, 200), true);
    const meshes = d.meshes();
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].vertices.length, 6);
    assert.equal(meshes[0].indices.length, 3);
    assert.equal(d.encode(320, 200).length, 4);
    assert.equal(d.readouts().squash, 2.5);
    assert.equal(d.stateHash(), 0x0123456789abcdefn);
    d.free();
  });

  // Negative status codes decode the last error message from WASM linear memory and throw.
  it("throws decoded error message when WASM returns negative status", () => {
    const SoftBodies = softBodiesApi(makeFakeExports({
      physics_softbody_preset: () => -2,
    }));
    const d = new SoftBodies();
    assert.throws(() => d.preset("ball"), /SoftBodies error: bad handle/);
  });
});
