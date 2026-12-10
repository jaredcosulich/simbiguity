import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { granularApi } from "../demos/granular/granular.js";

describe("granularApi", () => {
  // Real compiled physics WASM produces identical 64-bit state hashes across instances and conserves ground-field volume.
  it("runs real physics WASM deterministically across granular presets", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_physics_wasm.wasm", import.meta.url),
    );
    const { instance } = await WebAssembly.instantiate(wasmBytes, {});
    const Granular = granularApi(instance.exports);

    const a = new Granular();
    const b = new Granular();
    assert.equal(a.stateHash() ^ b.stateHash(), 0n);

    const hg = a.readouts();
    assert.ok(hg.grains > 0, `expected hourglass grains, got ${hg.grains}`);
    assert.ok(hg.beverlooRate > 0, `expected positive Beverloo rate, got ${hg.beverlooRate}`);
    assert.ok(a.encode(320, 200).length > 0);

    a.preset("beach-walk");
    b.preset("beach-walk");
    assert.equal(a.stateHash() ^ b.stateHash(), 0n);
    const beach = a.readouts();
    assert.ok(beach.footprintVol > 0, `expected footprint volume > 0, got ${beach.footprintVol}`);
    assert.ok(
      beach.volumeError <= 1e-9,
      `expected ground field volume conservation <= 1e-9, got ${beach.volumeError}`,
    );

    a.preset("ball-crater");
    b.preset("ball-crater");
    assert.equal(a.stateHash() ^ b.stateHash(), 0n);

    a.free();
    b.free();
  });
});
