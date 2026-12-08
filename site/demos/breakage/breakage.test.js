import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { breakageApi } from "./breakage.js";

function makeFakeExports(overrides = {}) {
  const mem = new WebAssembly.Memory({ initial: 1 });
  const errBytes = new TextEncoder().encode("bad breakage handle");
  new Uint8Array(mem.buffer, 64, errBytes.length).set(errBytes);
  return {
    memory: mem,
    physics_last_error_ptr: () => 64,
    physics_last_error_len: () => errBytes.length,
    physics_breakage_new: () => 1,
    physics_breakage_preset: () => 0,
    physics_breakage_set_height: () => 0,
    physics_breakage_set_floor: () => 0,
    physics_breakage_set_seed: () => 0,
    physics_breakage_drop: () => 0,
    physics_breakage_seek: () => 0,
    physics_breakage_frame: () => 1,
    physics_breakage_pause: () => 0,
    physics_breakage_orbit: () => 0,
    physics_breakage_zoom: () => 0,
    physics_breakage_idle: () => 1,
    physics_breakage_mesh_count: () => 1,
    physics_breakage_mesh_vertices_ptr: () => 128,
    physics_breakage_mesh_vertices_len: () => 6,
    physics_breakage_mesh_indices_ptr: () => 256,
    physics_breakage_mesh_indices_len: () => 3,
    physics_breakage_encode: () => 4,
    physics_breakage_commands_ptr: () => 512,
    physics_breakage_readout: (_h, i) => i * 1.5,
    physics_breakage_hash_lo: () => 0x89abcdef,
    physics_breakage_hash_hi: () => 0x01234567,
    physics_breakage_free: () => 0,
    ...overrides,
  };
}

describe("breakageApi", () => {
  // Wraps handle lifecycle, controls, meshes, encoding, readouts and 64-bit state hash assembly.
  it("wraps WASM exports and assembles 64-bit state hash", () => {
    const Breakage = breakageApi(makeFakeExports());
    const d = new Breakage();
    d.preset("drop-bench");
    d.setHeight(1.2);
    d.setFloor("oak");
    d.setSeed(7);
    d.drop();
    d.seek(20);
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
    assert.equal(d.readouts().totalPieces, 4.5);
    assert.equal(d.stateHash(), 0x0123456789abcdefn);
    d.free();
  });

  // Negative status codes decode the last error message from WASM linear memory and throw.
  it("throws decoded error message when WASM returns negative status", () => {
    const Breakage = breakageApi(makeFakeExports({
      physics_breakage_preset: () => -2,
    }));
    const d = new Breakage();
    assert.throws(() => d.preset("glass-stone"), /Breakage error: bad breakage handle/);
  });

  // Real compiled physics WASM shatters glass on stone, spares glass on carpet, keeps brass intact, and hashes identically across runs.
  it("runs real physics WASM deterministically across stone carpet and drop bench", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
    );
    const { instance } = await WebAssembly.instantiate(wasmBytes, {});
    const Breakage = breakageApi(instance.exports);

    const a = new Breakage();
    const b = new Breakage();
    assert.equal(a.stateHash() ^ b.stateHash(), 0n);

    const stone = a.readouts();
    assert.ok(stone.glassPieces > 1, `expected glass shards on stone, got ${stone.glassPieces}`);
    assert.ok(stone.fractureCount >= 1);

    a.preset("glass-carpet");
    b.preset("glass-carpet");
    assert.equal(a.stateHash() ^ b.stateHash(), 0n);
    const carpet = a.readouts();
    assert.equal(carpet.glassPieces, 1);
    assert.equal(carpet.fractureCount, 0);

    a.preset("drop-bench");
    const bench = a.readouts();
    assert.ok(bench.glassPieces > 1);
    assert.equal(bench.brassPieces, 1);

    a.free();
    b.free();
  });
});
