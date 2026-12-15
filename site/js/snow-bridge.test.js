import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { CRYSTAL_MODELS, SCENES, SnowCrystal, SnowScene } from "./snow-bridge.js";
import { snowFromExports } from "./engines/snow.js";

const encoder = new TextEncoder();

/** Fake `simbiguity-snow-wasm` exports over a small linear memory. */
function fakeSnowExports() {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const put = (at, text) => {
    const b = encoder.encode(text);
    bytes.set(b, at);
    return b.length;
  };
  const calls = [];
  let errorLen = 0;
  const readoutsLen = put(256, JSON.stringify({ scene: "overnight", wall_cm: 0, ice_cm: 4.2 }));
  const crystalReadoutsLen = put(
    6144,
    JSON.stringify({ model: "reiter", habit: "dendrite", symmetry_error: 0 }),
  );
  new Uint8Array(memory.buffer, 7168, 16).set([
    200, 230, 255, 255, 200, 230, 255, 255, 200, 230, 255, 255, 200, 230, 255, 255,
  ]);
  new Float32Array(memory.buffer, 1024, 6).set([0, 1, 2, 0, 1, 0]);
  new Uint32Array(memory.buffer, 2048, 3).set([0, 1, 2]);
  new Float32Array(memory.buffer, 3072, 6).set([0, 0, 1, 0, 0, 1]);
  new Uint8Array(memory.buffer, 4096, 4).set([255, 160, 0, 255]);
  new Uint32Array(memory.buffer, 5120, 2).set([0x53494d42, 1]);

  const w = {
    memory,
    snow_abi_version: () => 1,
    snow_new: (code) => (code > 4 ? 0 : 7),
    snow_free: (h) => calls.push(["free", h]),
    snow_advance: (h, s) => {
      calls.push(["advance", h, s]);
      if (s < 0) {
        errorLen = put(0, "negative advance");
        return -1;
      }
      return 0;
    },
    snow_set_temp: (h, t) => { calls.push(["temp", h, t]); return 0; },
    snow_set_precip: (h, p) => { calls.push(["precip", h, p]); return 0; },
    snow_orbit: (h, dy, dp) => { calls.push(["orbit", h, dy, dp]); return 0; },
    snow_zoom: (h, f) => { calls.push(["zoom", h, f]); return 0; },
    snow_fingerprint: () => 42n,
    snow_det_probe: () => 1n,
    snow_det_replay: () => 1n,
    snow_mesh_count: () => 1,
    snow_mesh_vertices_ptr: () => 1024,
    snow_mesh_vertices_len: () => 6,
    snow_mesh_indices_ptr: () => 2048,
    snow_mesh_indices_len: () => 3,
    snow_mesh_surface_ptr: () => 3072,
    snow_mesh_surface_len: () => 6,
    snow_texture_count: () => 1,
    snow_texture_width: () => 1,
    snow_texture_height: () => 1,
    snow_texture_srgb: () => 0,
    snow_texture_pixels_ptr: () => 4096,
    snow_texture_pixels_len: () => 4,
    snow_encode: (h, width, height) => { calls.push(["encode", h, width, height]); return 2; },
    snow_commands_ptr: () => 5120,
    snow_readouts: () => readoutsLen,
    snow_text_ptr: () => 256,
    snow_last_error_ptr: () => 0,
    snow_last_error_len: () => errorLen,
    snow_crystal_new: (model, t, s, r, seed) => {
      calls.push(["crystal_new", model, t, s, r, seed]);
      return model > 1 ? 0 : 19;
    },
    snow_crystal_free: (h) => calls.push(["crystal_free", h]),
    snow_crystal_set_conditions: (h, t, s) => {
      calls.push(["crystal_cond", h, t, s]);
      return 0;
    },
    snow_crystal_step: (h, steps) => {
      calls.push(["crystal_step", h, steps]);
      return steps < 0 ? -1 : 0;
    },
    snow_crystal_clear_path: (h) => { calls.push(["crystal_clear", h]); return 0; },
    snow_crystal_push_layer: (h, t, s, steps) => {
      calls.push(["crystal_layer", h, t, s, steps]);
      return 0;
    },
    snow_crystal_run_path: (h) => { calls.push(["crystal_run", h]); return 0; },
    snow_crystal_reset: (h) => { calls.push(["crystal_reset", h]); return 0; },
    snow_crystal_render: (h, width, height) => {
      calls.push(["crystal_render", h, width, height]);
      return 16;
    },
    snow_crystal_pixels_ptr: () => 7168,
    snow_crystal_readouts: () => crystalReadoutsLen,
    snow_crystal_text_ptr: () => 6144,
    snow_crystal_fingerprint: () => 99n,
  };
  return { w, calls, put, setErrorLen: (n) => { errorLen = n; } };
}

describe("SnowScene", () => {
  // Scene codes match Rust's SceneKind enum 0 through 4.
  it("maps scene slugs to the bridge codes", () => {
    assert.deepEqual(SCENES, { overnight: 0, thaw: 1, pond: 2, steep: 3, warm: 4 });
  });

  // Forwards controls, copies meshes textures and command buffers out of linear
  // memory, and frees the handle cleanly.
  it("drives the snow bridge and copies buffers out of linear memory", () => {
    const { w, calls } = fakeSnowExports();
    const api = snowFromExports(w);
    const scene = api.scene("pond");
    scene.advance(1800);
    scene.setTemp(-6);
    scene.setPrecip(2.5);
    scene.orbit(0.1, 0.2);
    scene.zoom(1.1);
    assert.equal(scene.fingerprint(), 42n);
    assert.deepEqual(scene.readouts(), { scene: "overnight", wall_cm: 0, ice_cm: 4.2 });

    const meshes = scene.meshes();
    assert.equal(meshes.length, 1);
    assert.deepEqual([...meshes[0].vertices], [0, 1, 2, 0, 1, 0]);
    assert.deepEqual([...meshes[0].surface], [0, 0, 1, 0, 0, 1]);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, false);
    assert.deepEqual([...textures[0].pixels], [255, 160, 0, 255]);

    const cmd = scene.frame(640, 480);
    assert.deepEqual([...cmd], [0x53494d42, 1]);
    // Mutating WASM memory afterward does not affect copied command buffer.
    new Uint32Array(w.memory.buffer, 5120, 2).set([0, 0]);
    assert.deepEqual([...cmd], [0x53494d42, 1]);

    scene.free();
    scene.free(); // second free is a safe no-op
    assert.deepEqual(calls, [
      ["advance", 7, 1800],
      ["temp", 7, -6],
      ["precip", 7, 2.5],
      ["orbit", 7, 0.1, 0.2],
      ["zoom", 7, 1.1],
      ["encode", 7, 640, 480],
      ["free", 7],
    ]);
  });

  // A zero handle or negative status throws the UTF-8 error from WASM memory.
  it("throws the bridge error message on failure", () => {
    const { w, put, setErrorLen } = fakeSnowExports();
    setErrorLen(put(0, "unknown snow scene code 9"));
    assert.throws(() => new SnowScene(w, 9), /unknown snow scene code 9/);
    const scene = new SnowScene(w, 0);
    assert.throws(() => scene.advance(-1), /negative advance/);
  });
});

describe("SnowCrystal", () => {
  // Model codes match Rust's CrystalView::new codes 0 and 1.
  it("maps crystal model names to numeric codes", () => {
    assert.deepEqual(CRYSTAL_MODELS, { reiter: 0, "gravner-griffeath": 1 });
  });

  // Drives crystal path growth, RGBA rendering, readouts, fingerprint, and free.
  it("drives crystal growth paths and copies RGBA and readout buffers", () => {
    const { w, calls } = fakeSnowExports();
    const api = snowFromExports(w);
    const crystal = api.crystal({ model: "gravner-griffeath", tempC: -2, supersaturation: 0.12, radius: 32, seed: 5 });
    crystal.setConditions(-15, 0.24);
    crystal.step(12);
    crystal.growThrough([
      { tempC: -2, supersat: 0.12, steps: 14 },
      { tempC: -15, supersat: 0.25, steps: 200 },
    ]);
    crystal.reset();

    const px = crystal.render(2, 2);
    assert.equal(px.length, 16);
    assert.equal(px[0], 200);
    assert.deepEqual(crystal.readouts(), { model: "reiter", habit: "dendrite", symmetry_error: 0 });
    assert.equal(crystal.fingerprint(), 99n);

    crystal.free();
    crystal.free();
    assert.equal(calls[0][0], "crystal_new");
    assert.equal(calls[0][1], 1);
    assert.ok(calls.some((c) => c[0] === "crystal_run"));
    assert.equal(calls.filter((c) => c[0] === "crystal_free").length, 1);
  });

  // Rejects invalid model codes by throwing the UTF-8 bridge error message.
  it("throws when crystal allocation fails", () => {
    const { w, put, setErrorLen } = fakeSnowExports();
    setErrorLen(put(0, "invalid model_code"));
    assert.throws(() => new SnowCrystal(w, { model: 9 }), /invalid model_code/);
  });
});
