import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { BridgeVersionError } from "./bridge.js";
import {
  ABI_VERSION,
  ENGINE,
  EXPORTS,
  filmsFromExports,
  loadFilms,
} from "./films.js";
import { FilmsScene, SCENES } from "../films-bridge.js";

const EMPTY_WASM = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

function fakeExports(version, overrides = {}) {
  const buf = new ArrayBuffer(4096);
  const bytes = new Uint8Array(buf);
  const enc = new TextEncoder();
  const errBytes = enc.encode("mock bridge error");
  bytes.set(errBytes, 16);
  const roBytes = enc.encode('{"scene":"bubble","capThicknessNm":420}');
  bytes.set(roBytes, 128);
  new Float32Array(buf, 256, 6).set([1, 2, 3, 0, 1, 0]);
  new Uint32Array(buf, 512, 3).set([0, 1, 2]);
  new Uint8Array(buf, 640, 4).set([10, 20, 30, 255]);
  new Uint32Array(buf, 768, 2).set([7, 9]);

  const w = { memory: { buffer: buf } };
  for (const name of EXPORTS) w[name] = () => 0;
  w.films_abi_version = () => version;
  w.films_last_error_ptr = () => 16;
  w.films_last_error_len = () => errBytes.length;
  w.films_new = (code, seed) => (code <= 3 ? code * 100 + seed + 1 : 0);
  w.films_fingerprint = () => 98765n;
  w.films_mesh_version = () => 2;
  w.films_texture_version = () => 3;
  w.films_mesh_count = () => 1;
  w.films_mesh_vertices_ptr = () => 256;
  w.films_mesh_vertices_len = () => 6;
  w.films_mesh_indices_ptr = () => 512;
  w.films_mesh_indices_len = () => 3;
  w.films_mesh_surface_ptr = () => 256;
  w.films_mesh_surface_len = () => 0;
  w.films_texture_count = () => 1;
  w.films_texture_width = () => 1;
  w.films_texture_height = () => 1;
  w.films_texture_srgb = () => 1;
  w.films_texture_pixels_ptr = () => 640;
  w.films_texture_pixels_len = () => 4;
  w.films_encode = () => 2;
  w.films_commands_ptr = () => 768;
  w.films_readouts = () => roBytes.length;
  w.films_text_ptr = () => 128;
  return Object.assign(w, overrides);
}

describe("filmsFromExports", () => {
  // Validates ABI metadata and scene handle construction over fake bridge exports.
  it("checks ABI contract and constructs scenes by slug and numeric code", () => {
    assert.equal(ENGINE, "films");
    assert.equal(ABI_VERSION, 1);
    assert.equal(SCENES.bubble, 0);
    assert.equal(SCENES.foam, 3);
    assert.ok(EXPORTS.includes("films_abi_version"));
    assert.ok(EXPORTS.includes("films_fingerprint"));

    const api = filmsFromExports(fakeExports(ABI_VERSION));
    assert.equal(api.bridge.engine, "films");
    assert.equal(api.bridge.abiVersion, 1);

    const sim = api.scene("catenoid", 42);
    assert.equal(sim.handle, 143);
    assert.equal(sim.fingerprint(), 98765n);
    assert.equal(sim.meshVersion(), 2);
    assert.equal(sim.textureVersion(), 3);
    assert.equal(sim.step(0.5), 0);
    assert.equal(sim.setRatio(1.1), 0);
    assert.equal(sim.setEvaporation(4.0), 0);
    assert.equal(sim.pop(), 0);
    assert.equal(sim.blowFresh(), 0);
    assert.equal(sim.setCamera(0.1, 0.2, 1.5), 0);
    assert.equal(sim.orbit(0.05, 0.05), 0);
    assert.equal(sim.zoom(0.9), 0);

    const meshes = sim.meshes();
    assert.equal(meshes.length, 1);
    assert.deepEqual([...meshes[0].indices], [0, 1, 2]);
    assert.equal(meshes[0].surface, null);

    const textures = sim.textures();
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual([...textures[0].pixels], [10, 20, 30, 255]);

    assert.deepEqual([...sim.frame(320, 200)], [7, 9]);
    assert.deepEqual(sim.readouts(), { scene: "bubble", capThicknessNm: 420 });

    sim.free();
    assert.equal(sim.handle, 0);
  });

  // Rejects mismatched ABI version with BridgeVersionError before running exports.
  it("refuses an unsupported films ABI version", () => {
    assert.throws(() => filmsFromExports(fakeExports(ABI_VERSION + 1)), BridgeVersionError);
  });
});

describe("FilmsScene", () => {
  // Throws the decoded UTF-8 error when films_new returns a null handle or an export returns -1.
  it("surfaces UTF-8 bridge errors on invalid construction or failed calls", () => {
    const w = fakeExports(ABI_VERSION, { films_set_ratio: () => -1 });
    assert.throws(() => new FilmsScene(w, 99, 1), /mock bridge error/);
    const sim = new FilmsScene(w, 0, 1);
    assert.throws(() => sim.setRatio(9.0), /mock bridge error/);
    sim.free();
  });
});

describe("loadFilms", () => {
  // Rejects an empty WebAssembly module lacking films_abi_version with BridgeVersionError.
  it("refuses a wasm binary that is not a films bridge", async () => {
    await assert.rejects(loadFilms(EMPTY_WASM), BridgeVersionError);
  });
});
