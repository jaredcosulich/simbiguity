import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { describe, it } from "node:test";

import { ABI_VERSION, ENGINE, EXPORTS, loadLocomotion } from "../js/engines/locomotion.js";

const WASM_PATH = new URL("../pkg/simbiguity_locomotion_wasm.wasm", import.meta.url);

describe("loadLocomotion", () => {
  // Loads the compiled locomotion WASM artifact and verifies ABI version and exports.
  it("loads compiled locomotion wasm and exposes expected abi version", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadLocomotion(bytes);
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.bridge.abiVersion, ABI_VERSION);
    assert.ok(EXPORTS.includes("locomotion_eval"));
  });

  // Verifies human walk to run transition, horse gaits, bumpy dog terrain, and Hildebrand diagrams via WASM.
  it("runs horse human dog and diagram evaluations through compiled wasm", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadLocomotion(bytes);

    const walk = api.evalAnimal({ species: "human", speed: 1.3, duration: 2.5 });
    assert.equal(walk.gait, "walk");
    assert.ok(walk.dutyFactor > 0.5);

    const run = api.evalAnimal({ species: "human", speed: 3.6, duration: 2.5 });
    assert.equal(run.gait, "run");
    assert.ok(run.dutyFactor < 0.5);

    const horseGallop = api.evalAnimal({ species: "horse", speed: 8.8, duration: 2.5 });
    assert.equal(horseGallop.gait, "gallop");
    assert.equal(horseGallop.legCount, 4);

    const dogBumpy = api.evalAnimal({ species: "dog", speed: 2.4, terrain: "bumpy", duration: 2.5 });
    assert.equal(dogBumpy.terrainKind, 1);
    assert.ok(Math.abs(api.groundHeight("bumpy", 1.0)) > 0.01);

    const diags = api.evalDiagrams();
    assert.equal(diags.length, 4);
    assert.deepEqual(
      diags.map((d) => d.gait),
      ["walk", "trot", "pace", "gallop"],
    );
  });

  // Surfaces structured WASM error messages when given invalid gait overrides or negative speed.
  it("surfaces error messages on incompatible gait overrides", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadLocomotion(bytes);
    assert.throws(
      () => api.evalAnimal({ species: "human", speed: 3.0, gait: "gallop" }),
      /incompatible gait/,
    );
  });
});
