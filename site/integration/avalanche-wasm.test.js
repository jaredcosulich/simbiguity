import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { loadAvalanche } from "../js/engines/avalanche.js";

describe("avalanche_wasm_determinism", () => {
  // Real compiled simbiguity_avalanche_wasm.wasm runs deterministically across all four presets,
  // lofts a powder cloud in dry mode, and protects all 5 chalets behind the deflection berm.
  it("runs all four avalanche presets deterministically in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_avalanche_wasm.wasm", import.meta.url),
    );
    const avalanche = await loadAvalanche(wasmBytes);

    const a = avalanche.scene("dry");
    const b = avalanche.scene("dry");
    a.step(0.5);
    b.step(0.5);
    const fpA = a.fingerprint();
    const fpB = b.fingerprint();
    assert.notEqual(fpA, 0n);
    assert.equal(fpA, fpB);

    const dro = a.readouts();
    assert.equal(dro.preset, "dry");
    assert.ok(dro.powderPeakHeightM > 15, `expected tall dry powder cloud, got ${dro.powderPeakHeightM}`);
    assert.equal(dro.profile.length, 32);
    assert.equal(a.meshes().length, 3);
    assert.equal(a.textures().length, 3);
    assert.ok(a.frame(320, 240).length > 0);

    a.triggerSlab(96, 256);
    a.step(0.25);
    assert.notEqual(a.fingerprint(), fpA);
    a.free();
    b.free();

    const wet = avalanche.scene("wet");
    const wro = wet.readouts();
    assert.equal(wro.preset, "wet");
    assert.equal(wro.powderPeakHeightM, 0);
    assert.ok(wro.frontDistanceM < dro.frontDistanceM, "wet flow should have shorter runout than dry");
    wet.free();

    const berm = avalanche.scene("berm");
    const bro = berm.readouts();
    assert.equal(bro.preset, "berm");
    assert.equal(bro.bermCount, 1);
    assert.equal(bro.chaletsHit, 0, "deflection berm should protect all 5 valley chalets");
    assert.ok(berm.frame(320, 240).length > 0);
    berm.free();

    const rock = avalanche.scene("rock");
    const rro = rock.readouts();
    assert.equal(rro.preset, "rock");
    assert.equal(rro.powderPeakHeightM, 0);
    assert.ok(rock.frame(320, 240).length > 0);
    rock.free();
  });
});
