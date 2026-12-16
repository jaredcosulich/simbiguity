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

  // Verifies undulating swimmers and flapping birds through compiled locomotion WASM.
  it("runs trout eel pigeon gull and hummingbird through compiled wasm", async () => {
    const bytes = await readFile(WASM_PATH);
    const api = await loadLocomotion(bytes);

    const trout = api.evalSwimmer({ preset: "trout", duration: 4.0 });
    assert.equal(trout.mode, "carangiform");
    assert.ok(trout.strouhal >= 0.2 && trout.strouhal <= 0.4);
    assert.equal(trout.midline.length, 21);

    const eel = api.evalSwimmer({ preset: "eel", duration: 4.0 });
    assert.equal(eel.mode, "anguilliform");
    assert.ok(eel.envelope[1] > trout.envelope[1]);

    const pigeon = api.evalFlyer({ preset: "pigeon", mode: "sequence", duration: 7.0 });
    assert.ok(Math.abs(pigeon.minSpeed - 8.44) <= 0.01);
    assert.equal(pigeon.stalled, true);

    const gull = api.evalFlyer({ preset: "gull", duration: 1.0 });
    assert.ok(gull.pennycuickHz < pigeon.pennycuickHz);

    const hum = api.evalFlyer({ preset: "hummingbird", targetSpeed: 0.0, duration: 2.0 });
    assert.equal(hum.regime, "hover");
    assert.ok(hum.airspeed < 0.2);
  });
});
