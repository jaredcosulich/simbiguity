import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  FLIGHT_REGIME_NAMES,
  FLYER_PRESETS,
  FLY_MODES,
  GAIT_CODES,
  GAIT_NAMES,
  SPECIES,
  SWIMMER_PRESETS,
  SWIM_MODE_NAMES,
  TERRAIN,
  decodeAnimalOutput,
  decodeDiagramsOutput,
  decodeFlyerOutput,
  decodeSwimmerOutput,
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

  const packSwimSample = (modeCode = 1) => {
    const vals = [
      3.5, 2.7, 0.0, 0.77, 4.0, 0.06, 0.31, 0.25, 0.25, 0.22, 0.85, 0.3, 0.285, modeCode, 2,
      0.0, 0.0, 0.3, 0.03,
      0.04, 1.0,
      2,
      3.4, 0.76, 0.315, 0.25,
      3.5, 0.77, 0.31, 0.25,
    ];
    f64.set(vals, outOffset / 8);
    outLen = vals.length;
    return outLen;
  };

  const packFlySample = (regimeCode = 1, stalled = 0) => {
    const vals = [
      4.0, 48.0, 8.2, 13.5, 0.0, 13.5, 13.5, 8.44, 7.72, 7.72, 65.4, 0.67, 0.4, 0.05,
      3.92, 0.45, 0.45, 4.2, regimeCode, stalled, 0.3, 0.1, 0.05, 1.0, 0.25,
      2,
      3.9, 46.6, 8.1, 13.4, 3.9, regimeCode,
      4.0, 48.0, 8.2, 13.5, 3.92, regimeCode,
    ];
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
    locomotion_swim_eval: (pr) => packSwimSample(pr === 1 ? 0 : pr === 2 ? 2 : 1),
    locomotion_swim_live_init: (_slot, pr) => packSwimSample(pr === 1 ? 0 : 1),
    locomotion_swim_live_step: () => packSwimSample(1),
    locomotion_fly_eval: (_pr, mode) => packFlySample(mode === 2 ? 3 : 1, mode === 2 ? 1 : 0),
    locomotion_fly_live_init: (pr) => packFlySample(pr === 2 ? 2 : 1, 0),
    locomotion_fly_live_step: () => packFlySample(1, 0),
    locomotion_paddock_new: () => 1,
    locomotion_paddock_free: () => {},
    locomotion_paddock_advance: () => 0,
    locomotion_paddock_set_speed: () => 0,
    locomotion_paddock_set_gait_override: () => 0,
    locomotion_paddock_set_terrain: () => 0,
    locomotion_paddock_orbit: () => 0,
    locomotion_paddock_zoom: () => 0,
    locomotion_paddock_set_follow: () => 0,
    locomotion_paddock_set_camera_preset: () => 0,
    locomotion_paddock_mesh_version: () => 1,
    locomotion_paddock_mesh_count: () => 0,
    locomotion_paddock_mesh_vertices_ptr: () => 0,
    locomotion_paddock_mesh_vertices_len: () => 0,
    locomotion_paddock_mesh_indices_ptr: () => 0,
    locomotion_paddock_mesh_indices_len: () => 0,
    locomotion_paddock_mesh_surface_ptr: () => 0,
    locomotion_paddock_mesh_surface_len: () => 0,
    locomotion_paddock_mesh_skin_ptr: () => 0,
    locomotion_paddock_mesh_skin_len: () => 0,
    locomotion_paddock_texture_count: () => 0,
    locomotion_paddock_texture_width: () => 0,
    locomotion_paddock_texture_height: () => 0,
    locomotion_paddock_texture_srgb: () => 1,
    locomotion_paddock_texture_pixels_ptr: () => 0,
    locomotion_paddock_texture_pixels_len: () => 0,
    locomotion_paddock_encode: () => 0,
    locomotion_paddock_commands_ptr: () => 0,
    locomotion_paddock_commands_len: () => 0,
    locomotion_paddock_readouts: () => 0,
    locomotion_paddock_text_ptr: () => 0,
    locomotion_paddock_fingerprint: () => 1n,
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
    locomotion_fingerprint: () => 1n,
    locomotion_det_probe: () => 1n,
    locomotion_det_replay: () => 1n,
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

    const emptySwim = decodeSwimmerOutput([]);
    assert.equal(emptySwim.mode, "carangiform");
    assert.equal(emptySwim.midline.length, 0);

    const emptyFly = decodeFlyerOutput([]);
    assert.equal(emptyFly.regime, "cruise");
    assert.equal(emptyFly.stalled, false);
  });

  // Decodes swimmer and flyer evaluation and live-step snapshots from fake exports.
  it("decodes swimmer and flyer snapshots from fake exports", () => {
    const api = locomotionFromExports(makeFakeLocomotionExports());
    assert.equal(SWIMMER_PRESETS.eel, 1);
    assert.equal(SWIM_MODE_NAMES[0], "anguilliform");
    assert.equal(FLYER_PRESETS.hummingbird, 2);
    assert.equal(FLY_MODES.sequence, 2);
    assert.equal(FLIGHT_REGIME_NAMES[3], "stall");

    const eel = api.evalSwimmer({ preset: "eel", freqHz: 3.0, ampM: 0.08 });
    assert.equal(eel.mode, "anguilliform");
    assert.equal(eel.midline.length, 2);
    assert.equal(eel.envelope.length, 2);
    assert.equal(eel.history.length, 2);

    const liveSwim0 = api.initSwimLive({ slot: 0, preset: "trout" });
    assert.equal(liveSwim0.mode, "carangiform");
    const liveSwim1 = api.stepSwimLive({ slot: 0, freqHz: 5.0, ampM: 0.06, steps: 4 });
    assert.ok(liveSwim1.strouhal > 0.2);

    const pigeonSeq = api.evalFlyer({ preset: "pigeon", mode: "sequence" });
    assert.equal(pigeonSeq.regime, "stall");
    assert.equal(pigeonSeq.stalled, true);
    assert.equal(pigeonSeq.history.length, 2);

    const hum = api.initFlyLive({ preset: "hummingbird", targetSpeed: 0 });
    assert.equal(hum.regime, "hover");
    const stepFly = api.stepFlyLive({ targetSpeed: 13.5, throttle: 1.0, steps: 3 });
    assert.equal(stepFly.regime, "cruise");
  });
});
