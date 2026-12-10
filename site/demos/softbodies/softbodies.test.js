import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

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

  // Real compiled physics WASM produces bit-identical 64-bit state hashes matching native Rust (0 diff).
  it("produces deterministic WASM state hashes matching native solver", async () => {
    // Golden 64-bit FNV-1a state hashes also asserted on native Rust in
    // crates/simbiguity-physics-wasm/src/softbody.rs (softbody_abi_roundtrip_and_hash_match).
    const NATIVE_BALL_IMPACT_HASH = 0x84ef449bd0241a53n;
    const NATIVE_WIRE_BENT_HASH = 0x76f2c6a335f0dd54n;

    const wasmBytes = fs.readFileSync(
      new URL("../../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
    );
    const { instance } = await WebAssembly.instantiate(wasmBytes, {});
    const SoftBodies = softBodiesApi(instance.exports);

    const a = new SoftBodies();
    const b = new SoftBodies();
    a.preset("ball-impact");
    b.preset("ball-impact");
    const ha = a.stateHash();
    const hb = b.stateHash();
    assert.equal(ha ^ hb, 0n);
    assert.equal(
      ha ^ NATIVE_BALL_IMPACT_HASH,
      0n,
      `ball-impact WASM hash 0x${ha.toString(16)} diverged from native 0x${NATIVE_BALL_IMPACT_HASH.toString(16)}`,
    );

    const r = a.readouts();
    assert.ok(r.squash > 15, `expected visible ball squash, got ${r.squash}`);
    assert.ok(r.volumeError < 5, `expected low volume error, got ${r.volumeError}`);

    a.preset("wire");
    b.preset("wire");
    const hwa = a.stateHash();
    assert.equal(hwa ^ b.stateHash(), 0n);
    assert.equal(
      hwa ^ NATIVE_WIRE_BENT_HASH,
      0n,
      `wire WASM hash 0x${hwa.toString(16)} diverged from native 0x${NATIVE_WIRE_BENT_HASH.toString(16)}`,
    );
    const rw = a.readouts();
    assert.ok(rw.primaryDeflection > 30, `expected bent copper wire, got ${rw.primaryDeflection}`);
    assert.ok(Math.abs(rw.secondaryDeflection) < 15, `expected straight steel rod, got ${rw.secondaryDeflection}`);

    a.free();
    b.free();
  });
});
