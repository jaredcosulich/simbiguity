import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import { loadPlants } from "../js/engines/plants.js";

describe("GardenScene", () => {
  // Compiled scalar and SIMD WASM builds produce identical geometry and botanical readouts for the same seed.
  it("runs scalar and simd wasm deterministically with identical branch geometry", async () => {
    const scalarBytes = await readFile(new URL("../pkg/simbiguity_plants_wasm.wasm", import.meta.url));
    const simdBytes = await readFile(new URL("../pkg/simbiguity_plants_wasm.simd.wasm", import.meta.url));
    const apiA = await loadPlants(scalarBytes);
    const apiB = await loadPlants(simdBytes);

    const a = apiA.scene("field-oak", { species: "oak", age: 30, seed: 42 });
    const b = apiB.scene("field-oak", { species: "oak", age: 30, seed: 42 });

    const ra = a.readouts();
    const rb = b.readouts();
    assert.deepEqual(ra, rb);
    assert.ok(ra.pipeResidual <= 1e-9, `pipe residual ${ra.pipeResidual} exceeded 1e-9`);
    assert.ok(Math.abs(ra.peakNm - 550) <= 20, `summer peak ${ra.peakNm} outside 550 +/- 20 nm`);

    const meshesA = a.meshes();
    const meshesB = b.meshes();
    assert.equal(meshesA.length, meshesB.length);
    for (let i = 0; i < meshesA.length; i++) {
      assert.deepEqual(
        new Uint32Array(meshesA[i].vertices.buffer),
        new Uint32Array(meshesB[i].vertices.buffer),
      );
      assert.deepEqual(meshesA[i].indices, meshesB[i].indices);
    }

    a.free();
    b.free();
  });
});
