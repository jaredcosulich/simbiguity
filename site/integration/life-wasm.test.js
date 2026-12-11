import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import { loadLife } from "../js/engines/life.js";

describe("LifeScene and lifeFromExports", () => {
  // Real compiled WASM produces deterministic cycles, garden survival/collapse, and Mendel 1866 chi-squared.
  it("runs real life wasm across cycles garden vines and mendel scenes", async () => {
    const bytes = await readFile(new URL("../pkg/simbiguity_life_wasm.wasm", import.meta.url));
    const api = await loadLife(bytes);

    const cycles = api.scene("cycles");
    const cRead = cycles.readouts();
    assert.equal(cRead.scene, "cycles");
    assert.ok(Math.abs(cRead.period - 9.472) < 0.02);
    assert.ok(cycles.chart(0, 320, 200).meshes.length > 0);
    assert.ok(cycles.chart(1, 320, 200).meshes.length > 0);
    cycles.free();

    const garden = api.scene("garden");
    assert.equal(garden.readouts().all_alive, true);
    garden.setGarden(520, 4, 28);
    assert.equal(garden.readouts().ladybirds_extinct, true);
    garden.free();

    const vinesA = api.scene("vines", { seed: 42 });
    const vinesB = api.scene("vines", { seed: 42 });
    assert.deepEqual(vinesA.readouts().sample_preview, vinesB.readouts().sample_preview);
    vinesA.free();
    vinesB.free();

    const mendel = api.scene("mendel");
    const mRead = mendel.readouts();
    assert.equal(mRead.total, 7324);
    assert.ok(Math.abs(mRead.chi_squared - 0.263) < 0.01);
    mendel.free();
  });
});
