import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { ABI_VERSION, ENGINE, EXPORTS, loadMoisture, moistureFromExports } from "./engines/moisture.js";
import { LIQUIDS, MoistureScene, SCENES } from "./moisture-bridge.js";

function fakeMoistureExports() {
  const memory = new WebAssembly.Memory({ initial: 1 });
  const bytes = new Uint8Array(memory.buffer);
  const errBytes = new TextEncoder().encode("moisture bridge error");
  bytes.set(errBytes, 0);
  const jsonBytes = new TextEncoder().encode(JSON.stringify({ scene: "cloth", ring_ratio: 4.5 }));
  bytes.set(jsonBytes, 64);
  new Float32Array(memory.buffer, 256, 6).set([0, 0, 0, 0, 1, 0]);
  new Uint32Array(memory.buffer, 320, 3).set([0, 1, 2]);
  new Float32Array(memory.buffer, 384, 6).set([0, 0, 1, 0, 0, 1]);
  new Uint8Array(memory.buffer, 448, 4).set([200, 180, 160, 255]);
  new Uint32Array(memory.buffer, 512, 2).set([11, 22]);

  const calls = [];
  const w = {
    memory,
    moisture_abi_version: () => ABI_VERSION,
    moisture_last_error_ptr: () => 0,
    moisture_last_error_len: () => errBytes.length,
    moisture_new: (code) => {
      calls.push(["new", code]);
      return code === 99 ? 0 : 1;
    },
    moisture_free: (h) => { calls.push(["free", h]); return 0; },
    moisture_advance: (h, s) => { calls.push(["advance", h, s]); return s < 0 ? -2 : 4; },
    moisture_drip: (h, u, v, liq) => { calls.push(["drip", h, u, v, liq]); return 0; },
    moisture_drip_screen: (h, px, py, width, height, liq) => {
      calls.push(["dripScreen", h, px, py, width, height, liq]);
      return px < width ? 1 : 0;
    },
    moisture_set_air: (h, t, rh) => { calls.push(["setAir", h, t, rh]); return 0; },
    moisture_orbit: (h, dy, dp) => { calls.push(["orbit", h, dy, dp]); return 0; },
    moisture_zoom: (h, f) => { calls.push(["zoom", h, f]); return 0; },
    moisture_mesh_count: () => 1,
    moisture_mesh_vertices_ptr: () => 256,
    moisture_mesh_vertices_len: () => 6,
    moisture_mesh_indices_ptr: () => 320,
    moisture_mesh_indices_len: () => 3,
    moisture_mesh_surface_ptr: () => 384,
    moisture_mesh_surface_len: () => 6,
    moisture_texture_count: () => 1,
    moisture_texture_width: () => 1,
    moisture_texture_height: () => 1,
    moisture_texture_srgb: () => 1,
    moisture_texture_pixels_ptr: () => 448,
    moisture_texture_pixels_len: () => 4,
    moisture_encode: () => 2,
    moisture_commands_ptr: () => 512,
    moisture_readouts: () => jsonBytes.length,
    moisture_text_ptr: () => 64,
    moisture_fingerprint: () => 1n,
    moisture_det_probe: () => 1n,
    moisture_det_replay: () => 1n,
  };
  return { w, calls };
}

describe("moistureFromExports", () => {
  // Validates the 28-export ABI contract, loadMoisture refusal on empty WASM, and slug lookup.
  it("validates ABI contract and creates scenes by slug", async () => {
    const { w, calls } = fakeMoistureExports();
    const api = moistureFromExports(w);
    assert.equal(ENGINE, "moisture");
    assert.equal(EXPORTS.length, 31);
    assert.equal(api.SCENES.cloth, 1);
    assert.equal(api.LIQUIDS.ink, 3);
    const s = api.scene("plaster");
    assert.ok(s instanceof MoistureScene);
    assert.deepEqual(calls, [["new", SCENES.plaster]]);
    s.free();
    const emptyWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
    await assert.rejects(loadMoisture(emptyWasm), /moisture/);
  });
});

describe("MoistureScene", () => {
  // Forwards advance, drip, dripScreen, setAir, orbit, zoom and frees once.
  it("forwards simulation and camera calls and decodes buffers", () => {
    const { w, calls } = fakeMoistureExports();
    const s = new MoistureScene(w, SCENES.cloth);
    assert.equal(s.advance(10), 4);
    s.drip(0.5, 0.5, LIQUIDS.tea);
    assert.equal(s.dripScreen(50, 50, 100, 100, LIQUIDS.coffee), true);
    assert.equal(s.dripScreen(200, 50, 100, 100, LIQUIDS.coffee), false);
    s.setAir(25, 0.35);
    s.orbit(0.1, -0.2);
    s.zoom(0.92);

    const meshes = s.meshes();
    assert.equal(meshes.length, 1);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);
    assert.equal(meshes[0].surface.length, 6);

    const textures = s.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual([...textures[0].pixels], [200, 180, 160, 255]);

    assert.deepEqual([...s.frame(100, 100)], [11, 22]);
    assert.deepEqual(s.readouts(), { scene: "cloth", ring_ratio: 4.5 });

    s.free();
    s.free();
    assert.equal(calls.filter((c) => c[0] === "free").length, 1);
  });

  // Throws the WASM engine's error text when construction or a call returns failure.
  it("throws engine error text on failed handle or negative status", () => {
    const { w } = fakeMoistureExports();
    assert.throws(() => new MoistureScene(w, 99), /moisture bridge error/);
    const s = new MoistureScene(w, SCENES.paper);
    assert.throws(() => s.advance(-1), /moisture bridge error/);
    s.free();
  });
});
