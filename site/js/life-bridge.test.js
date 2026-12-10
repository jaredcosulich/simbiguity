import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import {
  CROSS_MODES,
  LifeScene,
  readChart,
  readLastError,
  readReadoutsJson,
  SCENES,
} from "./life-bridge.js";
import { ABI_VERSION, ENGINE, EXPORTS, lifeFromExports, loadLife } from "./engines/life.js";

const enc = new TextEncoder();

function makeMockWasm() {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);

  const errBytes = enc.encode("invalid life handle");
  u8.set(errBytes, 16);

  const jsonBytes = enc.encode(JSON.stringify({ scene: "garden", all_alive: true, aphids: 550 }));
  u8.set(jsonBytes, 128);

  const labelBytes = enc.encode(JSON.stringify([{ text: "90", x: 1, y: 0 }]));
  u8.set(labelBytes, 256);

  f32.set([0, 1, 2, 3], 128);
  u32.set([0, 1, 2], 160);
  u32.set([7, 8, 9], 192);

  let freed = 0;
  return {
    get freed() {
      return freed;
    },
    memory: { buffer: buf },
    life_abi_version: () => ABI_VERSION,
    life_new: (code) => (code === 99 ? 0 : 1),
    life_free: () => {
      freed += 1;
      return 0;
    },
    life_last_error_ptr: () => 16,
    life_last_error_len: () => errBytes.length,
    life_step: () => 0,
    life_run_season: () => 0,
    life_set_cycles: () => 0,
    life_set_garden: () => 0,
    life_set_cross: () => 0,
    life_draw: () => 0,
    life_mesh_count: () => 1,
    life_mesh_vertices_ptr: () => 512,
    life_mesh_vertices_len: () => 4,
    life_mesh_indices_ptr: () => 640,
    life_mesh_indices_len: () => 3,
    life_commands_ptr: () => 768,
    life_commands_len: () => 3,
    life_labels_ptr: () => 256,
    life_labels_len: () => labelBytes.length,
    life_readouts: () => jsonBytes.length,
    life_text_ptr: () => 128,
  };
}

describe("readLastError and chart readout helpers", () => {
  // Bridge helpers decode UTF-8 errors, chart geometry, and readout JSON from WASM memory.
  it("decodes error text chart meshes commands labels and readout json", () => {
    const w = makeMockWasm();
    const check = (c) => c;
    assert.equal(readLastError(w), "invalid life handle");

    const chart = readChart(w, 1, 0, 320, 200, check);
    assert.equal(chart.meshes.length, 1);
    assert.deepEqual([...chart.meshes[0].vertices], [0, 1, 2, 3]);
    assert.deepEqual([...chart.meshes[0].indices], [0, 1, 2]);
    assert.deepEqual([...chart.commands], [7, 8, 9]);
    assert.equal(chart.labels[0].text, "90");

    const r = readReadoutsJson(w, 1, check);
    assert.equal(r.scene, "garden");
    assert.equal(r.all_alive, true);
  });
});

describe("LifeScene and lifeFromExports", () => {
  // Constructor throws decoded error on handle 0, exposes scene mutators, and frees handle once.
  it("wraps mock exports and handles errors and idempotent free", () => {
    const w = makeMockWasm();
    assert.throws(() => new LifeScene(w, 99), /invalid life handle/);

    const api = lifeFromExports(w);
    assert.equal(ENGINE, "life");
    assert.equal(EXPORTS.length, 22);
    assert.equal(api.SCENES.garden, SCENES.garden);
    assert.equal(api.CROSS_MODES.mendel1866, CROSS_MODES.mendel1866);

    const s = api.scene("garden", { seed: 7 });
    assert.equal(s.lastError(), "invalid life handle");
    assert.throws(() => s.check(-1), /invalid life handle/);
    s.step(0.5);
    s.runSeason(90);
    s.setCycles(6, 1.8);
    s.setGarden(520, 32, 4);
    s.setCross(0, 1, 1, 20, 42);
    assert.equal(s.chart(0, 300, 200).meshes.length, 1);
    assert.equal(s.readouts().aphids, 550);
    s.free();
    s.free();
    assert.equal(w.freed, 1);
  });

  // Real compiled WASM produces deterministic cycles, garden survival/collapse, and Mendel 1866 chi-squared.
  it("runs real life wasm across cycles garden vines and mendel scenes", async () => {
    const bytes = await readFile(new URL("../pkg/simbiguity_life_wasm.wasm", import.meta.url));
    const api = await loadLife(bytes);

    const cycles = api.scene("cycles");
    const cRead = cycles.readouts();
    assert.equal(cRead.scene, "cycles");
    assert.ok(Math.abs(cRead.period - 9.472) < 0.02);
    assert.ok(cycles.chart(0, 320, 200).meshes.length > 0);
    assert.ok(cycles.chart(1, 320, 200).meshes.length > 0);
    cycles.free();

    const garden = api.scene("garden");
    assert.equal(garden.readouts().all_alive, true);
    garden.setGarden(520, 4, 28);
    assert.equal(garden.readouts().ladybirds_extinct, true);
    garden.free();

    const vinesA = api.scene("vines", { seed: 42 });
    const vinesB = api.scene("vines", { seed: 42 });
    assert.deepEqual(vinesA.readouts().sample_preview, vinesB.readouts().sample_preview);
    vinesA.free();
    vinesB.free();

    const mendel = api.scene("mendel");
    const mRead = mendel.readouts();
    assert.equal(mRead.total, 7324);
    assert.ok(Math.abs(mRead.chi_squared - 0.263) < 0.01);
    mendel.free();
  });
});
