import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { breakageApi } from "../demos/breakage/breakage.js";

describe("breakageApi", () => {
  // Real compiled physics WASM shatters glass on stone, spares glass on carpet, keeps brass intact, and hashes identically across runs.
  it("runs real physics WASM deterministically across stone carpet and drop bench", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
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
