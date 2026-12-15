import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  FirefliesScene,
  NIGHT_PRESETS,
  PRESETS,
  readError,
  readMeshes,
  readReadouts,
  readTextures,
} from "./fireflies-bridge.js";
import { firefliesFromExports } from "./engines/fireflies.js";

const encoder = new TextEncoder();

/** Fake `simbiguity-fireflies-wasm` exports backed by a small linear memory. */
function fakeFirefliesExports() {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const put = (at, text) => {
    const encoded = encoder.encode(text);
    bytes.set(encoded, at);
    return encoded.length;
  };
  const calls = [];
  let errorLen = 0;
  let version = 1;
  const readoutsLen = put(
    256,
    JSON.stringify({
      preset: "dusk",
      time: 40.2,
      r: 0.998,
      psi: 1.1,
      meanFreqHz: 1.01,
      lit: 180,
      count: 180,
      firelights: 7,
      ev100: -2.3,
      eyeLevel: true,
      nightJd: NIGHT_PRESETS.full,
      moonLux: 0.2,
      moonAltDeg: 62.6,
      moonIllum: 0.998,
      colorTempK: 4943,
      history: [[0, 0.1, 0.05, 1.0]],
    }),
  );
  new Float32Array(memory.buffer, 1024, 6).set([0, 1, 2, 0, 1, 0]);
  new Uint32Array(memory.buffer, 2048, 3).set([0, 1, 2]);
  new Float32Array(memory.buffer, 3072, 6).set([0, 0, 1, 0, 0, 1]);
  new Uint8Array(memory.buffer, 4096, 4).set([40, 90, 30, 255]);
  new Uint32Array(memory.buffer, 5120, 3).set([0x53494d42, 1, 99]);

  const w = {
    memory,
    fireflies_abi_version: () => 1,
    fireflies_det_probe: () => 0n,
    fireflies_det_replay: () => 0n,
    fireflies_last_error_ptr: () => 0,
    fireflies_last_error_len: () => errorLen,
    fireflies_new: (code, seed) => {
      calls.push(["new", code, seed]);
      return code > 3 ? 0 : 17;
    },
    fireflies_free: (h) => calls.push(["free", h]),
    fireflies_advance: (h, s) => {
      calls.push(["advance", h, s]);
      if (s < 0) {
        errorLen = put(0, "non-positive time step");
        return -1;
      }
      return 0;
    },
    fireflies_set_controls: (h, eps, rad, adapt, torchOn, torchPeriod, wallOn) => {
      calls.push(["set_controls", h, eps, rad, adapt, torchOn, torchPeriod, wallOn]);
      return 0;
    },
    fireflies_torch_pulse: (h, strength) => {
      calls.push(["torch_pulse", h, strength]);
      return 0;
    },
    fireflies_pick_torch: (h, px, py, width, height) => {
      calls.push(["pick_torch", h, px, py, width, height]);
      return px >= 0 ? 1 : 0;
    },
    fireflies_orbit: (h, dy, dp) => {
      calls.push(["orbit", h, dy, dp]);
      return 0;
    },
    fireflies_zoom: (h, f) => {
      calls.push(["zoom", h, f]);
      return 0;
    },
    fireflies_set_eye_level: (h, en) => {
      calls.push(["set_eye_level", h, en]);
      return 0;
    },
    fireflies_set_night: (h, jd) => {
      calls.push(["set_night", h, jd]);
      if (!Number.isFinite(jd)) {
        errorLen = put(0, "invalid fireflies parameter");
        return -1;
      }
      return 0;
    },
    fireflies_mesh_version: () => version,
    fireflies_mesh_count: () => 2,
    fireflies_mesh_vertices_ptr: () => 1024,
    fireflies_mesh_vertices_len: () => 6,
    fireflies_mesh_indices_ptr: () => 2048,
    fireflies_mesh_indices_len: () => 3,
    fireflies_mesh_surface_ptr: () => 3072,
    fireflies_mesh_surface_len: (_h, id) => (id === 0 ? 6 : 0),
    fireflies_texture_count: () => 1,
    fireflies_texture_width: () => 1,
    fireflies_texture_height: () => 1,
    fireflies_texture_srgb: () => 1,
    fireflies_texture_pixels_ptr: () => 4096,
    fireflies_texture_pixels_len: () => 4,
    fireflies_encode: (h, width, height) => {
      calls.push(["encode", h, width, height]);
      return 3;
    },
    fireflies_commands_ptr: () => 5120,
    fireflies_commands_len: () => 3,
    fireflies_order_r: () => 0.998,
    fireflies_mean_frequency_hz: () => 1.01,
    fireflies_moon_lux: () => 0.2,
    fireflies_readouts: () => readoutsLen,
    fireflies_text_ptr: () => 256,
    fireflies_fingerprint: () => 12345n,
  };
  return { w, calls, put, setErrorLen: (n) => { errorLen = n; } };
}

describe("FirefliesScene", () => {
  // Preset codes and night Julian days match Rust constants.
  it("exposes preset codes and smoky mountains night julian days", () => {
    assert.deepEqual(PRESETS, { dusk: 0, waves: 1, torch: 2, wall: 3 });
    assert.ok(NIGHT_PRESETS.full > 2460000);
    assert.ok(NIGHT_PRESETS.quarter > NIGHT_PRESETS.full);
    assert.ok(NIGHT_PRESETS.new > NIGHT_PRESETS.quarter);
  });

  // Forwards controls, camera gestures, torch picking, and copies typed buffers from WASM memory.
  it("drives the fireflies bridge and copies buffers out of linear memory", () => {
    const { w, calls } = fakeFirefliesExports();
    const api = firefliesFromExports(w);
    const scene = api.scene("waves", 19);

    scene.advance(0.25);
    scene.setControls({
      epsilon: 0.015,
      radius: 9,
      adapt: 0.02,
      torchOn: true,
      torchPeriod: 1.22,
      wallOn: true,
    });
    scene.torchPulse(0.14);
    assert.equal(scene.pickTorch(120, 80, 720, 450), true);
    assert.equal(scene.pickTorch(-1, 80, 720, 450), false);
    scene.orbit(0.1, -0.05);
    scene.zoom(0.95);
    scene.setEyeLevel(true);
    scene.setNight(NIGHT_PRESETS.new);

    assert.equal(scene.orderR(), 0.998);
    assert.equal(scene.meanFrequencyHz(), 1.01);
    assert.equal(scene.moonLux(), 0.2);
    assert.equal(scene.meshVersion(), 1);
    assert.equal(scene.fingerprint(), 12345n);

    const meshes = scene.meshes();
    assert.equal(meshes.length, 2);
    assert.deepEqual([...meshes[0].vertices], [0, 1, 2, 0, 1, 0]);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);
    assert.deepEqual([...meshes[0].surface], [0, 0, 1, 0, 0, 1]);
    assert.equal(meshes[1].surface, null);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual([...textures[0].pixels], [40, 90, 30, 255]);

    assert.deepEqual([...scene.frame(720, 450)], [0x53494d42, 1, 99]);
    const ro = scene.readouts();
    assert.equal(ro.preset, "dusk");
    assert.equal(ro.ev100, -2.3);

    scene.free();
    scene.free();
    assert.equal(calls.filter((c) => c[0] === "free").length, 1);
  });

  // Exercises exported pure buffer reader helpers directly against linear memory.
  it("decodes error meshes textures and readouts with pure helper functions", () => {
    const { w, put, setErrorLen } = fakeFirefliesExports();
    setErrorLen(put(0, "custom bridge error"));
    assert.equal(readError(w), "custom bridge error");
    const check = (c) => c;
    assert.equal(readMeshes(w, 17, check).length, 2);
    assert.equal(readTextures(w, 17, check).length, 1);
    assert.equal(readReadouts(w, 17, check).firelights, 7);
  });

  // Surfaces Rust error messages as thrown Errors on failed construction or bridge calls.
  it("throws Rust error text when construction or bridge calls fail", () => {
    const { w, put, setErrorLen } = fakeFirefliesExports();
    setErrorLen(put(0, "unknown fireflies preset code"));
    assert.throws(() => new FirefliesScene(w, 99), /unknown fireflies preset code/);

    const scene = new FirefliesScene(w, 0);
    assert.throws(() => scene.advance(-1), /non-positive time step/);
    assert.throws(() => scene.setNight(Number.NaN), /invalid fireflies parameter/);
    scene.free();
  });
});
