import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { IceScene, LOADS, PRESETS } from "./ice-bridge.js";

function makeFakeWasm() {
  const buf = new ArrayBuffer(4096);
  const bytes = new Uint8Array(buf);
  const errText = new TextEncoder().encode("boom ice error");
  bytes.set(errText, 16);

  const jsonText = new TextEncoder().encode(JSON.stringify({ freezingPointC: -1.92, totalIceCm: 22 }));
  bytes.set(jsonText, 128);

  new Float32Array(buf, 256, 8).set([0, 0, 0, 0, 1, 0, 1, 2]);
  new Uint32Array(buf, 320, 3).set([0, 1, 2]);
  new Uint32Array(buf, 384, 4).set([10, 20, 30, 40]);
  new Uint8Array(buf, 512, 16).fill(200);

  const calls = [];
  const w = {
    memory: { buffer: buf },
    ice_new: (code) => {
      calls.push(["new", code]);
      return code === 99 ? 0 : 7;
    },
    ice_free: (h) => calls.push(["free", h]),
    ice_last_error_ptr: () => 16,
    ice_last_error_len: () => errText.length,
    ice_advance: (h, d) => {
      calls.push(["advance", h, d]);
      return d < 0 ? -1 : 0;
    },
    ice_set_weather: (h, t, ws, sf) => {
      calls.push(["weather", h, t, ws, sf]);
      return 0;
    },
    ice_set_salinity: (h, s) => {
      calls.push(["salinity", h, s]);
      return 0;
    },
    ice_set_load: (h, c) => {
      calls.push(["load", h, c]);
      return 0;
    },
    ice_set_thickness: (h, cm) => {
      calls.push(["thickness", h, cm]);
      return 0;
    },
    ice_set_snow_depth: (h, cm) => {
      calls.push(["snowDepth", h, cm]);
      return 0;
    },
    ice_orbit: (h, y, p) => {
      calls.push(["orbit", h, y, p]);
      return 0;
    },
    ice_zoom: (h, f) => {
      calls.push(["zoom", h, f]);
      return 0;
    },
    ice_mesh_version: () => 3,
    ice_texture_version: () => 5,
    ice_fingerprint: () => 123456n,
    ice_profile_len: () => 8,
    ice_profile_ptr: () => 256,
    ice_mesh_count: () => 1,
    ice_mesh_vertices_ptr: () => 256,
    ice_mesh_vertices_len: () => 6,
    ice_mesh_indices_ptr: () => 320,
    ice_mesh_indices_len: () => 3,
    ice_mesh_surface_ptr: () => 256,
    ice_mesh_surface_len: () => 6,
    ice_texture_count: () => 1,
    ice_texture_width: () => 2,
    ice_texture_height: () => 2,
    ice_texture_srgb: () => 1,
    ice_texture_pixels_ptr: () => 512,
    ice_texture_pixels_len: () => 16,
    ice_encode: () => 4,
    ice_commands_ptr: () => 384,
    ice_readouts: () => jsonText.length,
    ice_text_ptr: () => 128,
  };
  return { w, calls };
}

describe("IceScene", () => {
  // Copies meshes, textures, profile floats, command words, and JSON readouts out of WASM memory.
  it("wraps setters buffer copies and cleanup for a valid ice scene", () => {
    const { w, calls } = makeFakeWasm();
    assert.equal(PRESETS["polar-sea"], 4);
    assert.equal(LOADS.car, 3);

    const sim = new IceScene(w, PRESETS["black-ice"]);
    sim.advance(2.5);
    sim.setWeather(-12, 4, 0.02);
    sim.setSalinity(35);
    sim.setLoad("car");
    sim.setThicknessCm(20);
    sim.setSnowDepthCm(10);
    sim.orbit(0.1, -0.1);
    sim.zoom(0.95);

    assert.equal(sim.meshVersion(), 3);
    assert.equal(sim.textureVersion(), 5);
    assert.equal(sim.fingerprint(), 123456n);
    assert.equal(sim.profile().length, 8);

    const meshes = sim.meshes();
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].vertices.length, 6);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);
    assert.equal(meshes[0].surface.length, 6);

    const textures = sim.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.equal(textures[0].pixels.length, 16);

    assert.deepEqual([...sim.frame(640, 480)], [10, 20, 30, 40]);
    assert.deepEqual(sim.readouts(), { freezingPointC: -1.92, totalIceCm: 22 });

    sim.free();
    sim.free();
    assert.equal(calls.filter((c) => c[0] === "free").length, 1);
  });

  // Surfaces WASM last-error strings when allocation fails or a setter returns a negative code.
  it("throws decoded WASM error messages on invalid handle or failing call", () => {
    const { w } = makeFakeWasm();
    assert.throws(() => new IceScene(w, 99), /boom ice error/);
    const sim = new IceScene(w, 1);
    assert.throws(() => sim.advance(-1), /boom ice error/);
    sim.free();
  });
});
