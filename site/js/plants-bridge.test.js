import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  COMPETITION,
  FALL_MODES,
  FOREST_PRESETS,
  ForestStand,
  GardenScene,
  PROBE_KINDS,
  readChart,
  readForestMeshes,
  readForestTextures,
  readLastError,
  readMeshes,
  readReadoutsJson,
  ROOT_MODES,
  SCENES,
  SPECIES,
} from "./plants-bridge.js";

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
  u8.set([12, 34, 56, 255, 78, 90, 12, 255, 1, 2, 3, 255, 4, 5, 6, 255], 2048);

  f32.set([1, 2, 3, 0, 1, 0], 128);
  f32.set([0, 4, 0.5, 0, 1, 2, 0.1, 0], 256);
  f32.set([0.34, 0.28, 0.22, 0.16], 288);
  f32.set([0, 0, 0, -0.3, 0.005, 0.004, 0, 2], 304);
  u32.set([0, 1, 2], 160);
  u32.set([11, 22, 33], 192);

  let freed = 0;
  let lastSpecies = null;
  let lastComp = null;
  let lastWind = null;
  let lastStepDt = null;
  let lastFallDt = null;
  let lastFallMode = null;
  let lastProbe = null;
  let lastDrought = null;
  let lastRootMode = null;
  let lastWater = null;
  let lastRootDays = null;
  let lastRingsArgs = null;
  return {
    get freed() { return freed; },
    get lastSpecies() { return lastSpecies; },
    get lastComp() { return lastComp; },
    get lastWind() { return lastWind; },
    get lastStepDt() { return lastStepDt; },
    get lastFallDt() { return lastFallDt; },
    get lastFallMode() { return lastFallMode; },
    get lastProbe() { return lastProbe; },
    get lastDrought() { return lastDrought; },
    get lastRootMode() { return lastRootMode; },
    get lastWater() { return lastWater; },
    get lastRootDays() { return lastRootDays; },
    get lastRingsArgs() { return lastRingsArgs; },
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
    plants_fall_step: (_h, dt) => { lastFallDt = dt; return 0; },
    plants_fall_set_mode: (_h, code) => { lastFallMode = code; return 0; },
    plants_fall_drop_single: (_h, code) => { lastProbe = code; return 0; },
    plants_fall_instance_count: () => 2,
    plants_fall_instances_ptr: () => 1024,
    plants_fall_instances_len: () => 8,
    plants_fall_trajectory_ptr: () => 1024,
    plants_fall_trajectory_len: () => 8,
    plants_step_roots: (_h, dtDays) => { lastRootDays = dtDays; return 0; },
    plants_water_soil: (_h, x, d, amt) => { lastWater = [x, d, amt]; return 0; },
    plants_set_drought: (_h, dr) => { lastDrought = dr; return 0; },
    plants_reset_roots: (_h, mode) => { lastRootMode = mode; return 0; },
    plants_soil_dims: () => (2 << 16) | 2,
    plants_soil_moisture_ptr: () => 288 * 4,
    plants_soil_moisture_len: () => 4,
    plants_root_segments_ptr: () => 304 * 4,
    plants_root_segments_len: () => 8,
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
    plants_rings_compute: (...args) => { lastRingsArgs = args; return jsonBytes.length; },
    plants_rings_bake_end_grain: (_h, sz) => sz * sz * 4,
    plants_rings_bake_plank: (_h, sz) => sz * sz * 4,
    plants_rings_pixels_ptr: () => 2048,
    plants_forest_new: (code) => (code === 99 ? 0 : 2),
    plants_forest_free: () => { freed += 1; return 0; },
    plants_forest_step: () => 0,
    plants_forest_set_year: () => 0,
    plants_forest_storm: () => 4,
    plants_forest_disturb_rect: () => 3,
    plants_forest_fell_at: () => 42,
    plants_forest_inspect_tree: () => jsonBytes.length,
    plants_forest_instances_ptr: () => 512,
    plants_forest_instances_len: () => 6,
    plants_forest_fallen_ptr: () => 1024,
    plants_forest_fallen_len: () => 8,
    plants_forest_light_grid_ptr: () => 512,
    plants_forest_light_grid_len: () => 4,
    plants_forest_history_ptr: () => 512,
    plants_forest_history_len: () => 6,
    plants_forest_readouts: () => jsonBytes.length,
    plants_forest_text_ptr: () => 128,
    plants_forest_orbit: () => 0,
    plants_forest_zoom: () => 0,
    plants_forest_set_camera: () => 0,
    plants_forest_set_season: () => 0,
    plants_forest_set_sun_hour: () => 0,
    plants_forest_pick: (_h, x) => (x >= -1 ? 1 : 0),
    plants_forest_pick_x: () => 24.5,
    plants_forest_pick_z: () => 31.25,
    plants_forest_mesh_version: () => 2,
    plants_forest_mesh_count: () => 1,
    plants_forest_mesh_vertices_ptr: () => 512,
    plants_forest_mesh_vertices_len: () => 6,
    plants_forest_mesh_indices_ptr: () => 640,
    plants_forest_mesh_indices_len: () => 3,
    plants_forest_mesh_surface_ptr: () => 512,
    plants_forest_mesh_surface_len: () => 4,
    plants_forest_texture_version: () => 5,
    plants_forest_texture_count: () => 1,
    plants_forest_texture_width: () => 2,
    plants_forest_texture_height: () => 2,
    plants_forest_texture_srgb: () => 0,
    plants_forest_texture_pixels_ptr: () => 2048,
    plants_forest_texture_pixels_len: () => 16,
    plants_forest_encode: () => 3,
    plants_forest_commands_ptr: () => 768,
    plants_forest_fingerprint: () => 123456789n,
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
    assert.equal(SCENES["autumn-fall"], 7);
    assert.equal(SCENES["samara-dispersal"], 8);
    g.stepFall(0.04);
    assert.equal(w.lastFallDt, 0.04);
    g.setFallMode("compare");
    assert.equal(w.lastFallMode, FALL_MODES.compare);
    g.dropSingle("samara");
    assert.equal(w.lastProbe, PROBE_KINDS.samara);
    assert.equal(g.fallInstanceCount(), 2);
    assert.equal(g.fallInstances().length, 8);
    assert.equal(g.fallTrajectory().length, 8);
    assert.equal(SCENES["root-taproot"], 9);
    assert.equal(SCENES["root-hydrotropism"], 10);
    assert.equal(SCENES["root-drought"], 11);
    assert.equal(SCENES["root-competition"], 12);
    g.stepRoots(5);
    assert.equal(w.lastRootDays, 5);
    g.waterSoil(0.75, 0.3, 1.4);
    assert.deepEqual(w.lastWater, [0.75, 0.3, 1.4]);
    g.setDrought(0.95);
    assert.equal(w.lastDrought, 0.95);
    g.resetRoots("hydrotropism");
    assert.equal(w.lastRootMode, ROOT_MODES.hydrotropism);
    const soil = g.soilGrid();
    assert.equal(soil.nx, 2);
    assert.equal(soil.ny, 2);
    assert.equal(soil.moisture.length, 4);
    assert.equal(g.rootSegments().length, 8);
    g.orbit(0.1, 0.2);
    g.zoom(0.9);
    const rings = g.computeRings({ species: "pine", years: 100, droughtStart: 40, droughtLen: 10, droughtSeverity: 0.85, sampleOffset: 24, seed: 42 });
    assert.equal(rings.speciesName, "Oak");
    assert.equal(w.lastRingsArgs[1], SPECIES.pine);
    const eg = g.bakeEndGrain(2);
    assert.equal(eg.length, 16);
    assert.equal(eg[0], 12);
    const pl = g.bakePlank(2);
    assert.equal(pl.length, 16);
    assert.equal(pl[4], 78);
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
});

describe("ForestStand", () => {
  // Maps forest presets and Beech species code, reads typed views, and frees handle at most once.
  it("exposes beech species code forest presets typed buffers and idempotent free", () => {
    const w = makeMockWasm();
    assert.equal(SPECIES.beech, 6);
    assert.equal(FOREST_PRESETS.succession, 0);
    assert.equal(FOREST_PRESETS["storm-gap"], 1);
    assert.equal(FOREST_PRESETS.plantation, 2);
    assert.throws(() => new ForestStand(w, 99), /bad plants handle/);

    const stand = new ForestStand(w, FOREST_PRESETS.succession, 42);
    assert.equal(stand.step(5), 0);
    assert.equal(stand.setYear(100), 0);
    assert.equal(stand.storm(30, 30, 12, 0.9), 4);
    assert.equal(stand.disturbRect(1, 1, 3, 3), 3);
    assert.equal(stand.fellAt(25, 25), 42);
    assert.equal(stand.instances().length, 6);
    assert.equal(stand.fallen().length, 8);
    assert.equal(stand.lightGrid().length, 4);
    assert.equal(stand.history().length, 6);
    assert.equal(stand.readouts().speciesName, "Oak");
    assert.equal(stand.inspectTree(42).speciesName, "Oak");
    assert.equal(stand.orbit(0.1, -0.05), 0);
    assert.equal(stand.zoom(0.9), 0);
    assert.equal(stand.setCamera(0.6, 0.4, 70, 12), 0);
    assert.equal(stand.setSeason(288, 6), 0);
    assert.equal(stand.setSunHour(16.2), 0);
    assert.deepEqual(stand.pick(0, 0), { x: 24.5, z: 31.25 });
    assert.equal(stand.pick(-5, 0), null);
    assert.equal(stand.meshVersion(), 2);
    const fMeshes = stand.meshes();
    assert.equal(fMeshes.length, 1);
    assert.equal(fMeshes[0].surface.length, 4);
    assert.equal(stand.textureVersion(), 5);
    const fTex = stand.textures();
    assert.equal(fTex.length, 1);
    assert.equal(fTex[0].srgb, false);
    assert.equal(fTex[0].pixels.length, 16);
    const directMeshes = readForestMeshes(w, stand.handle, (c) => c);
    assert.equal(directMeshes.length, 1);
    assert.equal(directMeshes[0].vertices.length, 6);
    const directTex = readForestTextures(w, stand.handle, (c) => c);
    assert.equal(directTex.length, 1);
    assert.equal(directTex[0].width, 2);
    assert.deepEqual([...stand.frame(640, 400)], [11, 22, 33]);
    assert.equal(stand.fingerprint(), 123456789n);
    stand.free();
    stand.free();
    assert.equal(w.freed, 1);
  });

  // Negative status codes from ForestStand methods throw an Error carrying the decoded last error text.
  it("throws decoded error when forest method returns negative status", () => {
    const w = makeMockWasm();
    w.plants_forest_step = () => -1;
    const stand = new ForestStand(w, FOREST_PRESETS.plantation, 42);
    assert.throws(() => stand.step(1), /bad plants handle/);
    stand.free();
  });
});
