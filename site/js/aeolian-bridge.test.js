import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { AeolianScene, MATERIALS, SCENES } from "./aeolian-bridge.js";
import { aeolianFromExports } from "./engines/aeolian.js";

const encoder = new TextEncoder();

/** Fake `simbiguity-aeolian-wasm` exports backed by a 1-page WebAssembly.Memory. */
function fakeAeolianExports() {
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
    JSON.stringify({ scene: "barchans", u_star: 0.48, u_star_t: 0.23, saltating: true }),
  );
  new Float32Array(memory.buffer, 1024, 6).set([0, 1, 2, 0, 1, 0]);
  new Uint32Array(memory.buffer, 2048, 3).set([0, 1, 2]);
  new Float32Array(memory.buffer, 3072, 6).set([0, 0, 1, 0, 0, 1]);
  new Uint8Array(memory.buffer, 4096, 4).set([220, 180, 110, 255]);
  new Uint32Array(memory.buffer, 5120, 2).set([0x53494d42, 1]);

  const w = {
    memory,
    aeolian_abi_version: () => 1,
    aeolian_new: (code) => (code > 3 ? 0 : 11),
    aeolian_free: (h) => calls.push(["free", h]),
    aeolian_advance: (h, hrs) => {
      calls.push(["advance", h, hrs]);
      if (hrs < 0) {
        errorLen = put(0, "negative hours");
        return -1;
      }
      version += 1;
      return 0;
    },
    aeolian_set_wind: (h, u, deg) => {
      calls.push(["set_wind", h, u, deg]);
      version += 1;
      return 0;
    },
    aeolian_flip_wind: (h) => {
      calls.push(["flip_wind", h]);
      version += 1;
      return 0;
    },
    aeolian_set_material: (h, code) => {
      calls.push(["set_material", h, code]);
      if (code > 3) {
        errorLen = put(0, "unknown material code");
        return -1;
      }
      version += 1;
      return 0;
    },
    aeolian_orbit: (h, dy, dp) => { calls.push(["orbit", h, dy, dp]); return 0; },
    aeolian_zoom: (h, f) => { calls.push(["zoom", h, f]); return 0; },
    aeolian_mesh_version: () => version,
    aeolian_fingerprint: () => 99n,
    aeolian_det_probe: () => 1n,
    aeolian_det_replay: () => 1n,
    aeolian_mesh_count: () => 1,
    aeolian_mesh_vertices_ptr: () => 1024,
    aeolian_mesh_vertices_len: () => 6,
    aeolian_mesh_indices_ptr: () => 2048,
    aeolian_mesh_indices_len: () => 3,
    aeolian_mesh_surface_ptr: () => 3072,
    aeolian_mesh_surface_len: () => 6,
    aeolian_texture_count: () => 1,
    aeolian_texture_width: () => 1,
    aeolian_texture_height: () => 1,
    aeolian_texture_srgb: () => 1,
    aeolian_texture_pixels_ptr: () => 4096,
    aeolian_texture_pixels_len: () => 4,
    aeolian_encode: (h, width, height) => { calls.push(["encode", h, width, height]); return 2; },
    aeolian_commands_ptr: () => 5120,
    aeolian_readouts: () => readoutsLen,
    aeolian_text_ptr: () => 256,
    aeolian_last_error_ptr: () => 0,
    aeolian_last_error_len: () => errorLen,
  };
  return { w, calls, put, setErrorLen: (n) => { errorLen = n; } };
}

describe("AeolianScene", () => {
  // Scene and material slug maps match Rust SceneKind and MaterialKind codes 0 through 3.
  it("maps scene and material slugs to bridge codes", () => {
    assert.deepEqual(SCENES, { barchans: 0, threshold: 1, snowfence: 2, reversal: 3 });
    assert.deepEqual(MATERIALS, { sand: 0, "fine-sand": 1, "fresh-snow": 2, "old-snow": 3 });
  });

  // Forwards controls, copies meshes textures and command buffers from linear memory, and frees once.
  it("drives the aeolian bridge and copies buffers out of linear memory", () => {
    const { w, calls } = fakeAeolianExports();
    const api = aeolianFromExports(w);
    const scene = api.scene("barchans");

    scene.advance(6);
    scene.setWind(0.52, 180);
    scene.flipWind();
    scene.setMaterial("fresh-snow");
    scene.setMaterial(3);
    scene.orbit(0.1, -0.05);
    scene.zoom(0.9);
    assert.equal(scene.meshVersion(), 6);
    assert.equal(scene.fingerprint(), 99n);
    assert.deepEqual(scene.readouts(), {
      scene: "barchans",
      u_star: 0.48,
      u_star_t: 0.23,
      saltating: true,
    });

    const meshes = scene.meshes();
    assert.equal(meshes.length, 1);
    assert.deepEqual([...meshes[0].vertices], [0, 1, 2, 0, 1, 0]);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);
    assert.deepEqual([...meshes[0].surface], [0, 0, 1, 0, 0, 1]);

    const textures = scene.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual([...textures[0].pixels], [220, 180, 110, 255]);

    assert.deepEqual([...scene.frame(800, 600)], [0x53494d42, 1]);

    scene.free();
    scene.free();
    assert.equal(calls.filter((c) => c[0] === "free").length, 1);
  });

  // Surfaces Rust last-error messages as thrown JS Errors on bad scene code or failing calls.
  it("throws Rust error text when construction or bridge calls fail", () => {
    const { w, put, setErrorLen } = fakeAeolianExports();
    setErrorLen(put(0, "unknown aeolian scene code 99"));
    assert.throws(() => new AeolianScene(w, 99), /unknown aeolian scene code 99/);

    const scene = new AeolianScene(w, 0);
    assert.throws(() => scene.advance(-1), /negative hours/);
    assert.throws(() => scene.setMaterial(99), /unknown material code/);
    scene.free();
  });
});
