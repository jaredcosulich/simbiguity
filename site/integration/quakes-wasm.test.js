import assert from "node:assert/strict";
import fs from "node:fs";
import { describe, it } from "node:test";

import { loadQuakes } from "../js/engines/quakes.js";

describe("quakes_wasm", () => {
  // Real compiled simbiguity_quakes_wasm.wasm runs all four scenes deterministically in WebAssembly
  it("runs block, OFC, triangulate, and waves scenes deterministically in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_quakes_wasm.wasm", import.meta.url),
    );
    const engine = await loadQuakes(wasmBytes);

    // 1. Single spring-block stick-slip matches exact theory T = 2(Fs - Fd) / (k * v).
    engine.createScene({ scene: "block", paramA: 1, paramB: 0.28, seed: 42 });
    const blk1 = engine.step(200, 0.05);
    assert.equal(blk1.blocksCount, 1);
    assert.ok(blk1.readouts.slipCount >= 2);
    assert.ok(Math.abs(blk1.readouts.periodRatio - 1.0) <= 1e-6);

    // Bit-exact determinism check.
    engine.createScene({ scene: "block", paramA: 1, paramB: 0.28, seed: 42 });
    const blk2 = engine.step(200, 0.05);
    assert.equal(blk1.fingerprint, blk2.fingerprint);

    // 2. OFC cellular fault produces a populated Gutenberg-Richter histogram.
    engine.createScene({ scene: "ofc", paramA: 0.2, paramB: 4000, seed: 42 });
    const ofc = engine.step(20, 0.05);
    assert.equal(ofc.gridWidth, 36);
    assert.equal(ofc.gridHeight, 36);
    assert.ok(ofc.readouts.catalogSize >= 2000);
    assert.ok(ofc.readouts.akiB > 0.5 && ofc.readouts.akiB < 2.0);

    // 3. Three-station triangulation recovers true epicentre with sub-metre RMS misfit.
    engine.createScene({ scene: "triangulate", paramA: 6.2, paramB: 0, seed: 42 });
    const tri = engine.step(100, 0.25);
    assert.equal(tri.stationsCount, 3);
    assert.ok(tri.readouts.rmsKm < 1e-4);

    // 4. Shaking attenuation decays strictly from 10 km to 200 km.
    engine.createScene({ scene: "waves", paramA: 6.2, paramB: 0, seed: 42 });
    const waves = engine.step(100, 0.25);
    assert.equal(waves.stationsCount, 4);
    assert.ok(waves.stations[6] > waves.stations[16]);
    assert.ok(waves.stations[16] > waves.stations[26]);
    assert.ok(waves.stations[26] > waves.stations[36]);

    // 5. 3D Valley Town scene encodes PBR frames and steps 30 resonating buildings.
    engine.createScene({ scene: "town", paramA: 6.0, paramB: 10.0, seed: 42 });
    const town = engine.step(46, 0.12);
    assert.equal(town.readouts.sceneCode, 4);
    assert.equal(town.buildings.length, 30);
    const cmds = engine.frame(840, 560);
    assert.ok(cmds.length >= 100);
    assert.ok(engine.meshes().length > 30);
    assert.ok(engine.textures().length >= 6);
    assert.ok(engine.pick(0, 0) !== null);
  });
});
