import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  GAIT_CODES,
  GAIT_NAMES,
  SPECIES,
  TERRAIN,
  decodeAnimalOutput,
  decodeDiagramsOutput,
  locomotionFromExports,
} from "./locomotion.js";

function makeFakeLocomotionExports() {
  const buf = new ArrayBuffer(4096);
  const f64 = new Float64Array(buf);
  const outOffset = 64;
  let outLen = 0;

  const packAnimalSample = (gaitCode, legCount) => {
    const vals = [
      2.5, // time
      9.4, 1.28, 0.0, // pos
      3.8, 0.05, 0.0, // vel
      3.8, // speed
      3.8, // targetSpeed
      1.09, // froude
      gaitCode, // gait
      0.42, // dutyFactor
      1.85, // strideFreqHz
      0.03, // pitchRad
      1.35, // legLength
      1.55, // torsoLength
      0, // terrainKind
      legCount,
    ];
    for (let i = 0; i < legCount; i++) {
      vals.push(9.4, 1.28, 9.5, 0.65, 9.6, 0.0, 0.12, 0.4, i % 2 === 0 ? 1 : 0, i * 0.25);
    }
    // 2 history rows
    vals.push(2);
    vals.push(2.4, 9.0, 1.25, 3.8, 1, 0, 0, 1);
    vals.push(2.5, 9.4, 1.28, 3.8, 0, 1, 1, 0);
    f64.set(vals, outOffset / 8);
    outLen = vals.length;
    return outLen;
  };

  return {
    memory: { buffer: buf },
    locomotion_abi_version: () => ABI_VERSION,
    locomotion_last_error_ptr: () => 0,
    locomotion_last_error_len: () => 0,
    locomotion_out_ptr: () => outOffset,
    locomotion_out_len: () => outLen,
    locomotion_ground_height: (kind, x) => (kind === 1 ? 0.1 * Math.sin(x) : 0),
    locomotion_eval: (sp, _v, gait) => packAnimalSample(gait >= 0 ? gait : 2, sp === 0 ? 2 : 4),
    locomotion_live_init: (sp) => packAnimalSample(2, sp === 0 ? 2 : 4),
    locomotion_live_step: () => packAnimalSample(5, 4),
    locomotion_diagrams_eval: () => {
      const vals = [
        2, // count
        0, 1.65, 0.21, 0.66, 0.9, 0.25, 0.75, 0, 0.5, 2,
        0.0, 1, 1, 0, 1,
        0.5, 0, 1, 1, 1,
        2, 3.8, 1.09, 0.42, 1.8, 0.5, 0.0, 0, 0.5, 2,
        0.0, 1, 0, 0, 1,
        0.5, 0, 1, 1, 0,
      ];
      f64.set(vals, outOffset / 8);
      outLen = vals.length;
      return outLen;
    },
  };
}

describe("locomotion browser wrapper", () => {
  // Decodes evalAnimal, initLive, stepLive, groundHeight, and evalDiagrams from flat f64 buffers.
  it("decodes animal snapshots and diagrams from fake exports", () => {
    const api = locomotionFromExports(makeFakeLocomotionExports());
    assert.equal(api.bridge.engine, ENGINE);
    assert.equal(api.abiVersion, ABI_VERSION);
    assert.ok(EXPORTS.includes("locomotion_eval"));
    assert.equal(SPECIES.horse, 2);
    assert.equal(TERRAIN.bumpy, 1);
    assert.equal(GAIT_CODES.trot, 2);
    assert.equal(GAIT_NAMES[5], "gallop");

    assert.equal(api.groundHeight("flat", 1.5), 0);
    assert.ok(Math.abs(api.groundHeight("bumpy", Math.PI / 2) - 0.1) < 1e-12);

    const horse = api.evalAnimal({ species: "horse", speed: 3.8 });
    assert.equal(horse.gait, "trot");
    assert.equal(horse.legCount, 4);
    assert.equal(horse.legs.length, 4);
    assert.equal(horse.history.length, 2);
    assert.equal(horse.history[0].contacts.length, 4);

    const human = api.evalAnimal({ species: "human", speed: 3.2, gait: "run" });
    assert.equal(human.gait, "run");
    assert.equal(human.legCount, 2);
    assert.equal(human.history[0].contacts.length, 2);

    const live0 = api.initLive({ species: "horse", speed: 3.8 });
    assert.equal(live0.gait, "trot");
    const live1 = api.stepLive({ speed: 8.8, steps: 10 });
    assert.equal(live1.gait, "gallop");

    const diags = api.evalDiagrams();
    assert.equal(diags.length, 2);
    assert.equal(diags[0].gait, "walk");
    assert.equal(diags[1].gait, "trot");
    assert.equal(diags[1].samples.length, 2);
  });

  // Handles unknown gait codes and empty arrays gracefully when decoding raw buffers.
  it("falls back safely on unknown gait indices and empty buffers", () => {
    const emptyDiags = decodeDiagramsOutput([]);
    assert.deepEqual(emptyDiags, []);

    const raw = new Array(19).fill(0);
    raw[10] = 99;
    raw[17] = 0;
    const snap = decodeAnimalOutput(raw);
    assert.equal(snap.gait, "walk");
    assert.equal(snap.legs.length, 0);
    assert.equal(snap.history.length, 0);
  });
});
