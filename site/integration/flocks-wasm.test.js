import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import { loadFlocks } from "../js/engines/flocks.js";

describe("FlockScene", () => {
  // Real compiled scalar and SIMD WASM match the native Rust golden digest bit-for-bit (0 diff native vs WASM).
  it("runs real wasm deterministically across repeated instances", async () => {
    const NATIVE_WASM_GOLDEN_HASH = "0xde729de980453e14";
    const fnv1a64 = (f32) => {
      const bytes = new Uint8Array(f32.buffer, f32.byteOffset, f32.byteLength);
      let h = 0xcbf29ce484222325n;
      for (const byte of bytes) {
        h ^= BigInt(byte);
        h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
      }
      return `0x${h.toString(16).padStart(16, "0")}`;
    };

    const scalarBytes = await readFile(new URL("../pkg/simbiguity_flocks_wasm.wasm", import.meta.url));
    const simdBytes = await readFile(new URL("../pkg/simbiguity_flocks_wasm.simd.wasm", import.meta.url));
    const apiA = await loadFlocks(scalarBytes);
    const apiB = await loadFlocks(simdBytes);

    const a = apiA.scene("murmuration", { count: 48, seed: 42 });
    const b = apiB.scene("murmuration", { count: 48, seed: 42 });
    a.setWind(0);
    b.setWind(0);
    for (let i = 0; i < 20; i++) {
      a.step(1 / 30);
      b.step(1 / 30);
    }
    const ta = a.transforms();
    const tb = b.transforms();
    assert.equal(ta.length, 48 * 12);
    assert.deepEqual(
      new Uint32Array(ta.buffer, ta.byteOffset, ta.length),
      new Uint32Array(tb.buffer, tb.byteOffset, tb.length),
    );
    assert.equal(fnv1a64(ta), NATIVE_WASM_GOLDEN_HASH);
    assert.equal(fnv1a64(tb), NATIVE_WASM_GOLDEN_HASH);
    assert.equal(a.orderParameter(), b.orderParameter());

    const r = a.readouts();
    assert.equal(r.scene, "murmuration");
    assert.equal(r.count, 48);
    assert.ok(r.order_phi >= 0 && r.order_phi <= 1);
    a.free();
    b.free();
  });
});
