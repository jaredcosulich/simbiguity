import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  FlockScene,
  readChart,
  readLastError,
  readMeshes,
  readReadoutsJson,
  SCENES,
} from "./flocks-bridge.js";

const enc = new TextEncoder();

function makeMockWasm() {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);

  const errBytes = enc.encode("bad handle");
  u8.set(errBytes, 16);

  const jsonBytes = enc.encode(JSON.stringify({ scene: "murmuration", count: 2, order_phi: 0.9 }));
  u8.set(jsonBytes, 128);

  const labelBytes = enc.encode(JSON.stringify([{ text: "0.0", x: 0, y: 0 }]));
  u8.set(labelBytes, 256);

  // Mesh vertices at byte 512 (float index 128), indices at byte 640 (u32 index 160).
  f32.set([1, 2, 3, 0, 1, 0], 128);
  u32.set([0, 1, 2], 160);
  // Commands at byte 768 (u32 index 192).
  u32.set([11, 22, 33], 192);
  // Transforms at byte 1024 (float index 256).
  f32.set([1, 2, 3, 0.5, 0, 0, 0, 1, 1, 1, 1, 1], 256);

  let freed = 0;
  return {
    get freed() { return freed; },
    memory: { buffer: buf },
    flocks_new: (code) => (code === 99 ? 0 : 1),
    flocks_free: () => { freed += 1; return 0; },
    flocks_last_error_ptr: () => 16,
    flocks_last_error_len: () => errBytes.length,
    flocks_step: () => 0,
    flocks_order_parameter: () => 0.91,
    flocks_transforms_ptr: () => 1024,
    flocks_transforms_len: () => 12,
    flocks_set_predator_active: () => 0,
    flocks_steer_predator: () => 0,
    flocks_steer_predator_screen: () => 0,
    flocks_set_predator_pursue: () => 0,
    flocks_set_noise: () => 0,
    flocks_set_wind: () => 0,
    flocks_orbit: () => 0,
    flocks_zoom: () => 0,
    flocks_mesh_count: () => 1,
    flocks_mesh_vertices_ptr: () => 512,
    flocks_mesh_vertices_len: () => 6,
    flocks_mesh_indices_ptr: () => 640,
    flocks_mesh_indices_len: () => 3,
    flocks_encode: () => 3,
    flocks_commands_ptr: () => 768,
    flocks_chart_draw: () => 0,
    flocks_chart_mesh_count: () => 1,
    flocks_chart_mesh_vertices_ptr: () => 512,
    flocks_chart_mesh_vertices_len: () => 6,
    flocks_chart_mesh_indices_ptr: () => 640,
    flocks_chart_mesh_indices_len: () => 3,
    flocks_chart_commands_ptr: () => 768,
    flocks_chart_commands_len: () => 3,
    flocks_chart_labels_ptr: () => 256,
    flocks_chart_labels_len: () => labelBytes.length,
    flocks_readouts: () => jsonBytes.length,
    flocks_text_ptr: () => 128,
  };
}

describe("readLastError and bridge memory helpers", () => {
  // Helper functions decode UTF-8 errors, meshes, charts and JSON readouts from WASM memory.
  it("decodes error text meshes chart and readout json from memory", () => {
    const w = makeMockWasm();
    const check = (c) => c;
    assert.equal(readLastError(w), "bad handle");

    const meshes = readMeshes(w, 1, check);
    assert.equal(meshes.length, 1);
    assert.deepEqual([...meshes[0].vertices], [1, 2, 3, 0, 1, 0]);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);

    const chart = readChart(w, 1, 200, 100, check);
    assert.equal(chart.meshes.length, 1);
    assert.deepEqual([...chart.commands], [11, 22, 33]);
    assert.equal(chart.labels[0].text, "0.0");

    const r = readReadoutsJson(w, 1, check);
    assert.equal(r.scene, "murmuration");
    assert.equal(r.count, 2);
  });
});

describe("FlockScene", () => {
  // Constructor throws decoded error when flocks_new returns handle 0 and free is idempotent.
  it("surfaces constructor errors and frees handle once", () => {
    const w = makeMockWasm();
    assert.throws(() => new FlockScene(w, 99), /bad handle/);
    const s = new FlockScene(w, SCENES.murmuration);
    assert.equal(s.orderParameter(), 0.91);
    assert.equal(s.transforms().length, 12);
    assert.equal(s.frame(320, 200).length, 3);
    s.step(1 / 30);
    s.setPredatorActive(true);
    s.steerPredator(1, 2, 3);
    s.steerPredatorScreen(10, 20, 320, 200);
    s.setPredatorPursue();
    s.setNoise(0.2);
    s.setWind(0.5);
    s.orbit(0.1, 0.2);
    s.zoom(1.1);
    s.free();
    s.free();
    assert.equal(w.freed, 1);
  });
});
