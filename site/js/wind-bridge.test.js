import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { SCENES, WindScene } from "./wind-bridge.js";
import { windFromExports } from "./engines/wind.js";

const encoder = new TextEncoder();

/** Fake `simbiguity-wind-wasm` exports over a small linear memory. */
function fakeWindExports() {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const put = (at, text) => {
    const b = encoder.encode(text);
    bytes.set(b, at);
    return b.length;
  };
  const calls = [];
  let errorLen = 0;
  let version = 1;
  const readoutsLen = put(
    256,
    JSON.stringify({ scene: "ridge", mean_speed_m_s: 11, speed_up_pct: 32.1 }),
  );
  new Float32Array(memory.buffer, 1024, 6).set([0, 1, 2, 0, 1, 0]);
  new Uint32Array(memory.buffer, 2048, 3).set([0, 1, 2]);
  new Float32Array(memory.buffer, 3072, 6).set([0, 0, 1, 0, 0, 1]);
  new Uint8Array(memory.buffer, 4096, 4).set([128, 200, 90, 255]);
  new Uint32Array(memory.buffer, 5120, 2).set([0x53494d42, 1]);
  new Uint8Array(memory.buffer, 6144, 4).set([180, 128, 110, 160]);

  const w = {
    memory,
    wind_abi_version: () => 1,
    wind_new: (code) => {
      calls.push(["new", code]);
      return code > 3 ? 0 : 9;
    },
    wind_new_with: (code, speed, dir, roughness) => {
      calls.push(["new_with", code, speed, dir, roughness]);
      return code > 3 || !Number.isFinite(speed) || roughness <= 0 ? 0 : 11;
    },
    wind_free: (h) => calls.push(["free", h]),
    wind_advance: (h, s) => {
      calls.push(["advance", h, s]);
      if (s < 0) {
        errorLen = put(0, "negative advance");
        return -1;
      }
      version += 1;
      return 0;
    },
    wind_set_wind: (h, spd, deg) => {
      calls.push(["set_wind", h, spd, deg]);
      version += 1;
      return 0;
    },
    wind_set_roughness: (h, z0) => {
      calls.push(["set_roughness", h, z0]);
      if (z0 <= 0) {
        errorLen = put(0, "z0 must be positive");
        return -1;
      }
      version += 1;
      return 0;
    },
    wind_orbit: (h, dy, dp) => { calls.push(["orbit", h, dy, dp]); return 0; },
    wind_zoom: (h, f) => { calls.push(["zoom", h, f]); return 0; },
    wind_mesh_version: () => version,
    wind_fingerprint: () => 77n,
    wind_det_probe: () => 1n,
    wind_det_replay: () => 1n,
    wind_mesh_count: () => 1,
    wind_mesh_vertices_ptr: () => 1024,
    wind_mesh_vertices_len: () => 6,
    wind_mesh_indices_ptr: () => 2048,
    wind_mesh_indices_len: () => 3,
    wind_mesh_surface_ptr: () => 3072,
    wind_mesh_surface_len: () => 6,
    wind_texture_count: () => 1,
    wind_texture_width: () => 1,
    wind_texture_height: () => 1,
    wind_texture_srgb: () => 1,
    wind_texture_pixels_ptr: () => 4096,
    wind_texture_pixels_len: () => 4,
    wind_pack_field_texture: (h, agl) => { calls.push(["pack", h, agl]); return 4; },
    wind_packed_field_ptr: () => 6144,
    wind_encode: (h, width, height) => { calls.push(["encode", h, width, height]); return 2; },
    wind_commands_ptr: () => 5120,
    wind_readouts: () => readoutsLen,
    wind_text_ptr: () => 256,
    wind_last_error_ptr: () => 0,
    wind_last_error_len: () => errorLen,
  };
  return { w, calls, put, setErrorLen: (n) => { errorLen = n; } };
}

describe("WindScene", () => {
  // Scene codes match Rust's SceneKind enum 0 through 3.
  it("maps scene slugs to the bridge codes", () => {
    assert.deepEqual(SCENES, { calm: 0, gusty: 1, ridge: 2, forest: 3 });
  });

  // Forwards controls, copies meshes textures packed field and command buffers out
  // of linear memory, and frees the handle cleanly.
  it("drives the wind bridge and copies buffers out of linear memory", () => {
    const { w, calls } = fakeWindExports();
    const api = windFromExports(w);
    const scene = api.scene("ridge");
    scene.advance(0.1);
    scene.setWind(14, 240);
    scene.setRoughness(0.15);
    scene.orbit(0.1, 0.2);
    scene.zoom(0.95);
    assert.equal(scene.meshVersion(), 4);
    assert.equal(scene.fingerprint(), 77n);
    assert.deepEqual(scene.readouts(), { scene: "ridge", mean_speed_m_s: 11, speed_up_pct: 32.1 });

    const meshes = scene.meshes();
    assert.equal(meshes.length, 1);
    assert.deepEqual([...meshes[0].vertices], [0, 1, 2, 0, 1, 0]);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);
    assert.deepEqual([...meshes[0].surface], [0, 0, 1, 0, 0, 1]);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual([...textures[0].pixels], [128, 200, 90, 255]);

    const packed = scene.packFieldTexture(12);
    assert.deepEqual([...packed], [180, 128, 110, 160]);
    assert.deepEqual([...scene.frame(800, 600)], [0x53494d42, 1]);

    scene.free();
    scene.free();
    assert.equal(calls.filter((c) => c[0] === "free").length, 1);
  });

  // Surfaces Rust error messages as thrown JS Errors on bad handle or parameter.
  it("throws Rust error text when construction or bridge calls fail", () => {
    const { w, put, setErrorLen } = fakeWindExports();
    setErrorLen(put(0, "unknown wind scene code 99"));
    assert.throws(() => new WindScene(w, 99), /unknown wind scene code 99/);

    const scene = new WindScene(w, 0);
    assert.throws(() => scene.advance(-1), /negative advance/);
    assert.throws(() => scene.setRoughness(0), /z0 must be positive/);
    scene.free();
  });

  // Routes sceneWithConfig to wind_new_with when finite parameters are supplied, falling back to wind_new when absent or non-finite.
  it("routes sceneWithConfig to wind_new_with and falls back cleanly when unavailable", () => {
    const { w, calls, put, setErrorLen } = fakeWindExports();
    const api = windFromExports(w);

    const custom = api.sceneWithConfig("forest", 16, 220, 0.8);
    assert.deepEqual(calls[0], ["new_with", 3, 16, 220, 0.8]);
    custom.free();

    const fallbackNan = new WindScene(w, 2, { speed: Number.NaN, dir: 270, roughness: 0.03 });
    assert.deepEqual(calls[2], ["new", 2]);
    fallbackNan.free();

    setErrorLen(put(0, "bad roughness"));
    assert.throws(() => api.sceneWithConfig("ridge", 11, 270, 0), /bad roughness/);
  });
});
