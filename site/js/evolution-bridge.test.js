import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { EvolutionScene, PRESETS, readEvolutionMeshes, readEvolutionTextures } from "./evolution-bridge.js";

function makeFakeWasm(overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const enc = new TextEncoder();
  const payload = enc.encode(JSON.stringify({ preset: "clean-1848", melanic: 0.01 }));
  new Uint8Array(buf, 256, payload.length).set(payload);
  const errBytes = enc.encode("boom error");
  new Uint8Array(buf, 512, errBytes.length).set(errBytes);
  new Float32Array(buf, 1024, 6).set([1, 2, 3, 0, 1, 0]);
  new Uint32Array(buf, 1280, 3).set([0, 1, 2]);
  new Float32Array(buf, 1536, 6).set([0, 0, 1, 0, 0, 1]);
  new Uint8Array(buf, 2048, 4).set([255, 250, 240, 255]);
  new Uint32Array(buf, 2560, 2).set([7, 9]);
  new Float32Array(buf, 3072, 3).set([0.1, 0.5, 0.9]);

  const calls = [];
  const w = {
    memory: { buffer: buf },
    evolution_new: (code) => {
      calls.push(["new", code]);
      return 3;
    },
    evolution_free: (h) => calls.push(["free", h]),
    evolution_last_error_ptr: () => 512,
    evolution_last_error_len: () => errBytes.length,
    evolution_advance: (h, g) => (calls.push(["advance", h, g]), 0),
    evolution_set_soot: (h, v) => (calls.push(["soot", h, v]), 0),
    evolution_set_year: (h, v) => (calls.push(["year", h, v]), 0),
    evolution_set_predation: (h, v) => (calls.push(["predation", h, v]), 0),
    evolution_set_population: (h, v) => (calls.push(["pop", h, v]), 0),
    evolution_set_dominance: (h, v) => (calls.push(["dom", h, v]), 0),
    evolution_set_migration: (h, v) => (calls.push(["mig", h, v]), 0),
    evolution_orbit: (h, y, p) => (calls.push(["orbit", h, y, p]), 0),
    evolution_zoom: (h, f) => (calls.push(["zoom", h, f]), 0),
    evolution_mesh_version: () => 4,
    evolution_fingerprint: () => 999n,
    evolution_mesh_count: () => 1,
    evolution_mesh_vertices_ptr: () => 1024,
    evolution_mesh_vertices_len: () => 6,
    evolution_mesh_indices_ptr: () => 1280,
    evolution_mesh_indices_len: () => 3,
    evolution_mesh_surface_ptr: () => 1536,
    evolution_mesh_surface_len: () => 6,
    evolution_texture_count: () => 1,
    evolution_texture_width: () => 1,
    evolution_texture_height: () => 1,
    evolution_texture_srgb: () => 1,
    evolution_texture_pixels_ptr: () => 2048,
    evolution_texture_pixels_len: () => 4,
    evolution_encode: () => 2,
    evolution_commands_ptr: () => 2560,
    evolution_series_ptr: () => 3072,
    evolution_series_len: () => 3,
    evolution_readouts: () => payload.length,
    evolution_text_ptr: () => 256,
    evolution_step_cline_width: (m, s) => {
      calls.push(["stepClineWidth", m, s]);
      return Math.sqrt((3 * m) / s);
    },
    evolution_step_cline_frequency: (m, s, x) => {
      calls.push(["stepClineFrequency", m, s, x]);
      return x === 0 ? 0.5 : 0.464891;
    },
  };
  return { w: Object.assign(w, overrides), calls };
}

describe("EvolutionScene", () => {
  // Marshals setter calls, typed array copies, JSON readouts, and cleanup cleanly.
  it("forwards scene controls and copies typed arrays from linear memory", () => {
    assert.equal(PRESETS["clean-1848"], 0);
    assert.equal(PRESETS.cline, 4);

    const { w, calls } = makeFakeWasm();
    const s = new EvolutionScene(w, PRESETS["industrial-1895"]);
    s.advance(5);
    s.setSoot(0.8);
    s.setYear(1895);
    s.setPredation(0.5);
    s.setPopulation(200);
    s.setDominance(1.0);
    s.setMigration(0.15);
    s.orbit(0.1, 0.2);
    s.zoom(0.95);

    assert.equal(s.meshVersion(), 4);
    assert.equal(s.fingerprint(), 999n);
    assert.equal(s.meshes().length, 1);
    assert.equal(s.meshes()[0].vertices.length, 6);
    assert.equal(s.textures()[0].srgb, true);
    assert.deepEqual([...s.frame(320, 240)], [7, 9]);
    assert.equal(s.series().length, 3);
    assert.equal(s.readouts().preset, "clean-1848");

    s.free();
    s.free();
    assert.equal(calls.filter((c) => c[0] === "free").length, 1);
  });

  // Surfaces lastError string when constructor or setters report negative status.
  it("throws decoded UTF-8 error message on bridge failure", () => {
    const { w: badNew } = makeFakeWasm({ evolution_new: () => 0 });
    assert.throws(() => new EvolutionScene(badNew, 99), /boom error/);

    const { w: badSetter } = makeFakeWasm({ evolution_set_soot: () => -1 });
    const s = new EvolutionScene(badSetter, 0);
    assert.throws(() => s.setSoot(2.0), /boom error/);
    s.free();
  });

  // Copies optional GPU skinning buffers and textures cleanly through extracted readers.
  it("reads optional skin buffers and textures via readEvolutionMeshes and readEvolutionTextures", () => {
    const { w } = makeFakeWasm();
    new Float32Array(w.memory.buffer, 3584, 8).set([0, 1, 0, 0, 0.75, 0.25, 0, 0]);
    w.evolution_mesh_skin_ptr = () => 3584;
    w.evolution_mesh_skin_len = () => 8;
    const meshes = readEvolutionMeshes(w, 3, (c) => c);
    assert.equal(meshes.length, 1);
    assert.equal(meshes[0].skin.length, 8);
    assert.equal(meshes[0].skin[4], 0.75);
    assert.equal(meshes[0].skin[5], 0.25);

    const noSkin = readEvolutionMeshes({ ...w, evolution_mesh_skin_len: () => 0 }, 3, (c) => c);
    assert.equal(noSkin[0].skin, null);

    const textures = readEvolutionTextures(w, 3, (c) => c);
    assert.equal(textures.length, 1);
    assert.equal(textures[0].width, 1);
    assert.equal(textures[0].srgb, true);
  });

  // Forwards stepClineWidth and stepClineFrequency to the underlying WASM exports.
  it("forwards stepClineWidth and stepClineFrequency bridge calls", () => {
    const { w, calls } = makeFakeWasm();
    const s = new EvolutionScene(w, PRESETS.cline);
    const width = s.stepClineWidth(0.32, 0.005);
    const mid = s.stepClineFrequency(0.32, 0.005, 0);
    const centre = s.stepClineFrequency(0.32, 0.005, 0.5);
    assert.ok(Math.abs(width - Math.sqrt(192)) < 1e-12);
    assert.equal(mid, 0.5);
    assert.equal(centre, 0.464891);
    assert.deepEqual(calls.filter((c) => c[0].startsWith("stepCline")), [
      ["stepClineWidth", 0.32, 0.005],
      ["stepClineFrequency", 0.32, 0.005, 0],
      ["stepClineFrequency", 0.32, 0.005, 0.5],
    ]);
    s.free();
  });
});
