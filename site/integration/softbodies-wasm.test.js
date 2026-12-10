import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { softBodiesApi } from "../demos/softbodies/softbodies.js";

describe("softBodiesApi", () => {
  // Real compiled physics WASM produces bit-identical 64-bit state hashes matching native Rust (0 diff).
  it("produces deterministic WASM state hashes matching native solver", async () => {
    // Golden 64-bit FNV-1a state hashes also asserted on native Rust in
    // crates/simbiguity-physics-wasm/src/softbody.rs (softbody_abi_roundtrip_and_hash_match).
    const NATIVE_BALL_IMPACT_HASH = 0x84ef449bd0241a53n;
    const NATIVE_WIRE_BENT_HASH = 0x76f2c6a335f0dd54n;

    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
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
