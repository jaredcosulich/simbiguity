import { describe, it } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";

import { SCENES, SnowScene } from "./snow-bridge.js";
import { loadSnow, snowFromExports } from "./engines/snow.js";

const encoder = new TextEncoder();

/** Matches `GOLDEN_OVERNIGHT_FINGERPRINT` in `crates/simbiguity-snow-wasm/src/tests.rs`. */
const GOLDEN_OVERNIGHT_FINGERPRINT = 264160541290387634n;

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

describe("snow_deterministic", () => {
  // Real compiled simbiguity_snow_wasm.wasm reproduces the exact native Rust
  // 64-bit FNV-1a fingerprint with zero divergence and produces expected
  // winter physics across presets.
  it("matches the native Rust fingerprint bit for bit in WebAssembly", async () => {
    const wasmBytes = fs.readFileSync(
      new URL("../pkg/simbiguity_snow_wasm.wasm", import.meta.url),
    );
    const snow = await loadSnow(wasmBytes);

    const a = snow.scene("overnight");
    const b = snow.scene("overnight");
    assert.equal(a.fingerprint(), GOLDEN_OVERNIGHT_FINGERPRINT);
    assert.equal(b.fingerprint(), GOLDEN_OVERNIGHT_FINGERPRINT);
    const ro = a.readouts();
    assert.ok(ro.ground_depth_cm > 10);
    assert.equal(ro.wall_cm, 0);
    assert.equal(ro.steep_roof_cm, 0);

    a.advance(3600);
    assert.notEqual(a.fingerprint(), GOLDEN_OVERNIGHT_FINGERPRINT);
    a.free();
    b.free();

    const pond = snow.scene("pond");
    assert.ok(pond.readouts().ice_cm > 15);
    pond.free();

    const warm = snow.scene("warm");
    assert.equal(warm.readouts().ground_depth_cm, 0);
    assert.ok(warm.readouts().rain_mm > 10);
    warm.free();
  });
});
