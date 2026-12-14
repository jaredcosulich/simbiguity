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

    const daisy = api.scene("daisyworld");
    const dRead = daisy.readouts();
    assert.equal(dRead.scene, "daisyworld");
    assert.equal(dRead.lifeless, false);
    assert.ok(Math.abs(dRead.bare_temp_k - 299.9) <= 0.1);
    assert.ok(dRead.total_coverage > 0.3);
    assert.ok(daisy.chart(0, 320, 200).meshes.length > 0);
    assert.ok(daisy.chart(1, 320, 200).meshes.length > 0);

    daisy.setDaisyworld(1.0, true);
    assert.equal(daisy.readouts().lifeless, true);
    assert.equal(daisy.readouts().total_coverage, 0);

    daisy.setDaisyworld(1.75, false);
    assert.ok(daisy.readouts().total_coverage < 1e-6);
    daisy.free();

    const spatial = api.scene("spatial", { seed: 42 });
    const spInvasion = spatial.readouts();
    assert.equal(spInvasion.scene, "spatial");
    assert.equal(spInvasion.preset, "invasion");
    assert.equal(spatial.spatialRgba().length, 64 * 64 * 4);
    assert.ok(spInvasion.total_prey > 10);
    assert.ok(spatial.chart(0, 320, 200).meshes.length > 0);
    assert.ok(spatial.chart(1, 320, 200).meshes.length > 0);

    spatial.setSpatial("refuge", 0.18, 0.0, false);
    const spRefuge = spatial.readouts();
    assert.equal(spRefuge.preset, "refuge");
    assert.ok(spRefuge.refuge_ratio > 1.0);
    spatial.spatialAction("rabbits", 0.25, 0.25, 0.1);
    spatial.step(0.35);

    spatial.setSpatial("migration", 0.15, 2.2, false);
    assert.equal(spatial.readouts().preset, "migration");
    spatial.free();
  });
});
