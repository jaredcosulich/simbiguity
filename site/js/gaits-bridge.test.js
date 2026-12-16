import assert from "node:assert/strict";
import { describe, it } from "node:test";

import {
  PADDOCK_CAMERA_PRESETS,
  PADDOCK_GAITS,
  PADDOCK_SPECIES,
  PADDOCK_TERRAIN,
  PaddockScene,
  decodePaddockReadouts,
  readMeshBuffers,
  readTextureBuffers,
  resolveCode,
} from "./gaits-bridge.js";

function makeFakePaddockExports(opts = {}) {
  const buf = new ArrayBuffer(4096);
  const f32 = new Float32Array(buf);
  const u32 = new Uint32Array(buf);
  const u8 = new Uint8Array(buf);
  const enc = new TextEncoder();

  // Mesh 0 vertices at byte 0 (6 floats)
  f32.set([1, 2, 3, 0, 1, 0], 0);
  // Mesh 0 indices at byte 64 (3 u32)
  u32.set([0, 1, 2], 16);
  // Mesh 0 surface at byte 128 (6 floats)
  f32.set([0.5, 0.25, 1, 0, 0, 1], 32);
  // Texture 0 pixels at byte 256 (4 bytes RGBA)
  u8.set([10, 20, 30, 255], 256);
  // Command buffer at byte 512 (3 words)
  u32.set([7, 8, 9], 128);

  const readoutBytes = enc.encode(
    JSON.stringify({
      species: "horse",
      gait: "trot",
      time: 2.5,
      speed: 3.8,
      targetSpeed: 3.8,
      maxSpeed: 15.0,
      froude: 1.09,
      dutyFactor: 0.42,
      strideFreqHz: 1.85,
      legLength: 1.35,
      pitchRad: 0.02,
      posX: 9.5,
      posY: 1.28,
      terrainKind: 0,
      legCount: 4,
      activeDustPuffs: 3,
      follow: true,
      legs: [{ inContact: true, phase: 0.1, compression: 0.04 }],
      history: [[2.5, 9.5, 1.28, 3.8, 1, 0, 0, 1]],
    }),
  );
  u8.set(readoutBytes, 1024);

  const errBytes = enc.encode(opts.errorMessage ?? "bad paddock arg");
  u8.set(errBytes, 2048);

  const calls = [];
  let failNext = opts.failNext ?? false;
  let meshVer = 1;

  return {
    calls,
    exports: {
      memory: { buffer: buf },
      locomotion_last_error_ptr: () => 2048,
      locomotion_last_error_len: () => errBytes.length,
      locomotion_paddock_new: (sp, terr, seed) => {
        calls.push(["new", sp, terr, seed]);
        return opts.failNew ? 0 : 7;
      },
      locomotion_paddock_free: (h) => calls.push(["free", h]),
      locomotion_paddock_advance: (h, sec) => {
        calls.push(["advance", h, sec]);
        return failNext ? -1 : 0;
      },
      locomotion_paddock_set_speed: (h, v) => {
        calls.push(["setSpeed", h, v]);
        return v < 0 ? -1 : 0;
      },
      locomotion_paddock_set_gait_override: (h, c) => {
        calls.push(["setGait", h, c]);
        return 0;
      },
      locomotion_paddock_set_terrain: (h, c) => {
        calls.push(["setTerrain", h, c]);
        meshVer += 1;
        return 0;
      },
      locomotion_paddock_orbit: (h, dy, dp) => {
        calls.push(["orbit", h, dy, dp]);
        return 0;
      },
      locomotion_paddock_zoom: (h, f) => {
        calls.push(["zoom", h, f]);
        return 0;
      },
      locomotion_paddock_set_follow: (h, on) => {
        calls.push(["setFollow", h, on]);
        return 0;
      },
      locomotion_paddock_set_camera_preset: (h, p) => {
        calls.push(["setCam", h, p]);
        return 0;
      },
      locomotion_paddock_mesh_version: () => meshVer,
      locomotion_paddock_fingerprint: () => 0x1234n,
      locomotion_paddock_mesh_count: () => 2,
      locomotion_paddock_mesh_vertices_ptr: () => 0,
      locomotion_paddock_mesh_vertices_len: () => 6,
      locomotion_paddock_mesh_indices_ptr: () => 64,
      locomotion_paddock_mesh_indices_len: () => 3,
      locomotion_paddock_mesh_surface_ptr: () => 128,
      locomotion_paddock_mesh_surface_len: (_h, id) => (id === 0 ? 6 : 0),
      locomotion_paddock_texture_count: () => 1,
      locomotion_paddock_texture_width: () => 1,
      locomotion_paddock_texture_height: () => 1,
      locomotion_paddock_texture_srgb: () => (opts.failSrgb ? -1 : 1),
      locomotion_paddock_texture_pixels_ptr: () => 256,
      locomotion_paddock_texture_pixels_len: () => 4,
      locomotion_paddock_encode: (_h, w, h) => {
        calls.push(["encode", w, h]);
        return 3;
      },
      locomotion_paddock_commands_ptr: () => 512,
      locomotion_paddock_readouts: () => readoutBytes.length,
      locomotion_paddock_text_ptr: () => 1024,
    },
  };
}

describe("resolveCode", () => {
  // Resolves valid string names, numeric overrides, and unknown fallbacks cleanly.
  it("resolves string keys numeric codes and unknown fallbacks", () => {
    assert.equal(resolveCode("dog", PADDOCK_SPECIES, 2), PADDOCK_SPECIES.dog);
    assert.equal(resolveCode(3, PADDOCK_SPECIES, 2), 3);
    assert.equal(resolveCode("dragon", PADDOCK_SPECIES, 2), 2);
    assert.equal(resolveCode(Number.NaN, PADDOCK_TERRAIN, 0), 0);
  });
});

describe("decodePaddockReadouts", () => {
  // Decodes populated paddock telemetry including compact history contact bits.
  it("decodes compact JSON readouts and boolean foot contacts", () => {
    const out = decodePaddockReadouts({
      species: "dog",
      gait: "gallop",
      time: 3.2,
      speed: 4.4,
      targetSpeed: 4.5,
      maxSpeed: 12.0,
      froude: 4.38,
      dutyFactor: 0.28,
      strideFreqHz: 3.1,
      legLength: 0.45,
      pitchRad: -0.04,
      posX: 12.1,
      posY: 0.52,
      terrainKind: 1,
      legCount: 4,
      activeDustPuffs: 5,
      follow: false,
      legs: [{ inContact: false, phase: 0.5, compression: 0 }],
      history: [[3.2, 12.1, 0.52, 4.4, 1, 0, 1, 0]],
    });
    assert.equal(out.species, "dog");
    assert.equal(out.gait, "gallop");
    assert.equal(out.position.x, 12.1);
    assert.equal(out.follow, false);
    assert.equal(out.history.length, 1);
    assert.deepEqual(out.history[0].contacts, [true, false, true, false]);
  });

  // Applies safe default values when given null or empty readout payloads.
  it("applies safe defaults for null and empty payloads", () => {
    const empty = decodePaddockReadouts(null);
    assert.equal(empty.species, "horse");
    assert.equal(empty.gait, "walk");
    assert.equal(empty.legCount, 4);
    assert.equal(empty.follow, true);
    assert.deepEqual(empty.history, []);
    assert.deepEqual(empty.legs, []);
  });
});

describe("readMeshBuffers and readTextureBuffers", () => {
  // Copies typed-array slices for meshes with and without optional surface buffers.
  it("copies mesh and texture typed arrays from WASM linear memory", () => {
    const fake = makeFakePaddockExports();
    const meshes = readMeshBuffers(fake.exports, 7, 2);
    assert.equal(meshes.length, 2);
    assert.deepEqual(Array.from(meshes[0].vertices), [1, 2, 3, 0, 1, 0]);
    assert.deepEqual(Array.from(meshes[0].indices), [0, 1, 2]);
    assert.equal(meshes[0].surface?.length, 6);
    assert.equal(meshes[1].surface, null);

    const textures = readTextureBuffers(fake.exports, 7, 1, (c) => c);
    assert.equal(textures.length, 1);
    assert.equal(textures[0].srgb, true);
    assert.deepEqual(Array.from(textures[0].pixels), [10, 20, 30, 255]);
  });

  // Propagates check errors when texture sRGB query fails.
  it("throws when texture srgb validation rejects a negative status", () => {
    const fake = makeFakePaddockExports({ failSrgb: true });
    assert.throws(
      () =>
        readTextureBuffers(fake.exports, 7, 1, (c) => {
          if (c < 0) throw new Error("srgb error");
          return c;
        }),
      /srgb error/,
    );
  });
});

describe("PaddockScene", () => {
  // Drives lifecycle controls, mesh/texture uploads, frame encoding, readouts, and free.
  it("wraps handle controls uploads frame encoding readouts and free", () => {
    const fake = makeFakePaddockExports();
    const scene = new PaddockScene(fake.exports, { species: "horse", terrain: "flat", seed: 42 });
    assert.equal(scene.handle, 7);
    assert.equal(scene.meshVersion(), 1);
    assert.equal(scene.fingerprint(), 0x1234n);

    scene.setSpeed(3.8);
    scene.setGaitOverride("pace");
    scene.setGaitOverride(PADDOCK_GAITS.trot);
    scene.setTerrain("bumpy");
    assert.equal(scene.meshVersion(), 2);
    scene.orbit(0.1, -0.05);
    scene.zoom(1.1);
    scene.setFollow(false);
    scene.setCameraPreset("low");
    scene.setCameraPreset(PADDOCK_CAMERA_PRESETS.rear);
    scene.advance(0.5);

    assert.equal(scene.meshes().length, 2);
    assert.equal(scene.textures().length, 1);
    assert.deepEqual(Array.from(scene.frame(320, 180)), [7, 8, 9]);

    const snap = scene.readouts();
    assert.equal(snap.species, "horse");
    assert.equal(snap.gait, "trot");
    assert.equal(snap.history[0].contacts.length, 4);

    scene.free();
    assert.equal(scene.handle, 0);
    scene.free(); // idempotent
    assert.equal(fake.calls.filter((c) => c[0] === "free").length, 1);
  });

  // Throws descriptive WASM errors when allocation or mutating calls return failure codes.
  it("throws decoded WASM errors on allocation or negative status", () => {
    const failAlloc = makeFakePaddockExports({ failNew: true, errorMessage: "unknown species" });
    assert.throws(() => new PaddockScene(failAlloc.exports), /unknown species/);

    const fake = makeFakePaddockExports({ errorMessage: "negative speed" });
    const scene = new PaddockScene(fake.exports);
    assert.throws(() => scene.setSpeed(-2), /negative speed/);
  });
});
