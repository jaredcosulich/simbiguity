import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";

import {
  COMPETITION,
  GardenScene,
  readChart,
  readLastError,
  readMeshes,
  readReadoutsJson,
  SCENES,
  SPECIES,
} from "./plants-bridge.js";
import { loadPlants } from "./engines/plants.js";

const enc = new TextEncoder();

function makeMockWasm() {
  const buf = new ArrayBuffer(4096);
  const u8 = new Uint8Array(buf);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);

  const errBytes = enc.encode("bad plants handle");
  u8.set(errBytes, 16);

  const jsonBytes = enc.encode(JSON.stringify({
    scene: "field-oak",
    speciesName: "Oak",
    ageYears: 50,
    heightM: 11.49,
    crownWidthM: 8.55,
  }));
  u8.set(jsonBytes, 128);

  const labelBytes = enc.encode(JSON.stringify([{ text: "550 nm", x: 0.5, y: 1.0 }]));
  u8.set(labelBytes, 256);

  f32.set([1, 2, 3, 0, 1, 0], 128);
  u32.set([0, 1, 2], 160);
  u32.set([11, 22, 33], 192);

  let freed = 0;
  let lastSpecies = null;
  let lastComp = null;
  let lastWind = null;
  let lastStepDt = null;
  return {
    get freed() { return freed; },
    get lastSpecies() { return lastSpecies; },
    get lastComp() { return lastComp; },
    get lastWind() { return lastWind; },
    get lastStepDt() { return lastStepDt; },
    memory: { buffer: buf },
    plants_new: (code) => (code === 99 ? 0 : 1),
    plants_free: () => { freed += 1; return 0; },
    plants_last_error_ptr: () => 16,
    plants_last_error_len: () => errBytes.length,
    plants_grow_year: () => 0,
    plants_set_age: () => 0,
    plants_set_species: (_h, code) => { lastSpecies = code; return 0; },
    plants_set_competition: (_h, code) => { lastComp = code; return 0; },
    plants_set_season: () => 0,
    plants_set_sun_hour: () => 0,
    plants_set_wind: (_h, speed) => { lastWind = speed; return 0; },
    plants_step_wind: (_h, dt) => { lastStepDt = dt; return 0; },
    plants_orbit: () => 0,
    plants_zoom: () => 0,
    plants_mesh_version: () => 3,
    plants_mesh_count: () => 1,
    plants_mesh_vertices_ptr: () => 512,
    plants_mesh_vertices_len: () => 6,
    plants_mesh_indices_ptr: () => 640,
    plants_mesh_indices_len: () => 3,
    plants_encode: () => 3,
    plants_commands_ptr: () => 768,
    plants_chart_draw: () => 0,
    plants_chart_mesh_count: () => 1,
    plants_chart_mesh_vertices_ptr: () => 512,
    plants_chart_mesh_vertices_len: () => 6,
    plants_chart_mesh_indices_ptr: () => 640,
    plants_chart_mesh_indices_len: () => 3,
    plants_chart_commands_ptr: () => 768,
    plants_chart_commands_len: () => 3,
    plants_chart_labels_ptr: () => 256,
    plants_chart_labels_len: () => labelBytes.length,
    plants_readouts: () => jsonBytes.length,
    plants_text_ptr: () => 128,
  };
}

describe("readLastError and plants bridge memory helpers", () => {
  // Decodes UTF-8 error text, static meshes, spectrum chart buffers, and JSON readouts from WASM memory.
  it("decodes error text meshes chart and readout json from memory", () => {
    const w = makeMockWasm();
    const check = (c) => c;
    assert.equal(readLastError(w), "bad plants handle");

    const meshes = readMeshes(w, 1, check);
    assert.equal(meshes.length, 1);
    assert.deepEqual([...meshes[0].vertices], [1, 2, 3, 0, 1, 0]);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);

    const chart = readChart(w, 1, 280, 140, check);
    assert.equal(chart.meshes.length, 1);
    assert.deepEqual([...chart.commands], [11, 22, 33]);
    assert.equal(chart.labels[0].text, "550 nm");

    const r = readReadoutsJson(w, 1, check);
    assert.equal(r.scene, "field-oak");
    assert.equal(r.speciesName, "Oak");
    assert.equal(r.ageYears, 50);
  });
});

describe("GardenScene", () => {
  // Constructor surfaces decoded WASM errors on handle 0 and free releases handle at most once.
  it("surfaces constructor errors maps species and competition codes and frees once", () => {
    const w = makeMockWasm();
    assert.throws(() => new GardenScene(w, 99), /bad plants handle/);
    const g = new GardenScene(w, SCENES["field-oak"]);
    assert.equal(g.lastError(), "bad plants handle");
    assert.equal(g.meshVersion(), 3);
    assert.equal(g.meshes().length, 1);
    assert.equal(g.frame(320, 200).length, 3);
    assert.equal(g.chart(280, 140).meshes.length, 1);
    assert.equal(g.readouts().speciesName, "Oak");
    g.growYear();
    g.setAge(25);
    g.setSpecies("maple");
    assert.equal(w.lastSpecies, SPECIES.maple);
    g.setCompetition("stand");
    assert.equal(w.lastComp, COMPETITION.stand);
    g.setSeason(286, 8);
    g.setSunHour(16);
    g.setWind(7.5);
    assert.equal(w.lastWind, 7.5);
    g.stepWind(0.05);
    assert.equal(w.lastStepDt, 0.05);
    assert.equal(SCENES["birch-breeze"], 4);
    assert.equal(SCENES["storm-sapling"], 5);
    assert.equal(SCENES["meadow-gusts"], 6);
    g.orbit(0.1, 0.2);
    g.zoom(0.9);
    g.free();
    g.free();
    assert.equal(w.freed, 1);
  });

  // Negative status codes from WASM methods throw an Error carrying the decoded last error text.
  it("throws decoded error when a method returns a negative code", () => {
    const w = makeMockWasm();
    w.plants_set_season = () => -2;
    const g = new GardenScene(w, SCENES["field-oak"]);
    assert.throws(() => g.setSeason(999, 20), /bad plants handle/);
    g.free();
  });

  // Compiled scalar and SIMD WASM builds produce identical geometry and botanical readouts for the same seed.
  it("runs scalar and simd wasm deterministically with identical branch geometry", async () => {
    const scalarBytes = await readFile(new URL("../pkg/simbiguity_plants_wasm.wasm", import.meta.url));
    const simdBytes = await readFile(new URL("../pkg/simbiguity_plants_wasm.simd.wasm", import.meta.url));
    const apiA = await loadPlants(scalarBytes);
    const apiB = await loadPlants(simdBytes);

    const a = apiA.scene("field-oak", { species: "oak", age: 30, seed: 42 });
    const b = apiB.scene("field-oak", { species: "oak", age: 30, seed: 42 });

    const ra = a.readouts();
    const rb = b.readouts();
    assert.deepEqual(ra, rb);
    assert.ok(ra.pipeResidual <= 1e-9, `pipe residual ${ra.pipeResidual} exceeded 1e-9`);
    assert.ok(Math.abs(ra.peakNm - 550) <= 20, `summer peak ${ra.peakNm} outside 550 +/- 20 nm`);

    const meshesA = a.meshes();
    const meshesB = b.meshes();
    assert.equal(meshesA.length, meshesB.length);
    for (let i = 0; i < meshesA.length; i++) {
      assert.deepEqual(
        new Uint32Array(meshesA[i].vertices.buffer),
        new Uint32Array(meshesB[i].vertices.buffer),
      );
      assert.deepEqual(meshesA[i].indices, meshesB[i].indices);
    }

    a.free();
    b.free();
  });
});
