import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { loadAeolian } from "./engines/aeolian.js";
import { loadAvalanche } from "./engines/avalanche.js";
import { loadFrameHost } from "./engines/frame.js";
import { loadGlaciers } from "./engines/glaciers.js";
import { loadHurricanes } from "./engines/hurricanes.js";
import { loadLava } from "./engines/lava.js";
import { loadWind } from "./engines/wind.js";
import {
  TERRAIN_LAYER_SPECS,
  compositeLayerInto,
  compositeTerrainAtlas,
  meanLuma,
  periodicWorley,
} from "./terrain-atlas-composite.js";
import {
  streamTerrainScannedAtlas,
  uploadSceneTexturesPreservingAtlas,
} from "./terrain-atlas-stream.js";

const PKG_DIR = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "pkg");

function makeFakeScan(size, seedOffset) {
  const albedo = new Uint8Array(size * size * 4);
  const surface = new Uint8Array(size * size * 4);
  const detail = new Uint8Array(size * size * 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const i = (y * size + x) * 4;
      const v = (x * 13 + y * 29 + seedOffset) & 255;
      albedo[i] = 110 + (v & 63);
      albedo[i + 1] = 108 + ((v >> 1) & 63);
      albedo[i + 2] = 104 + ((v >> 2) & 63);
      albedo[i + 3] = v;
      surface[i] = 128 + ((x & 7) - 4) * 6;
      surface[i + 1] = 128 + ((y & 7) - 4) * 6;
      surface[i + 2] = 140 + (v & 63);
      surface[i + 3] = 190 + (v & 63);
      detail[i] = 128;
      detail[i + 1] = 128;
      detail[i + 2] = 128;
      detail[i + 3] = 220;
    }
  }
  return {
    albedo: { width: size, height: size, data: albedo },
    surface: { width: size, height: size, data: surface },
    detail: { width: size, height: size, data: detail },
  };
}

describe("periodicWorley", () => {
  // Wraps seamlessly across integer UV boundaries with bounded distance and edge outputs.
  it("wraps periodically across tile edges and returns bounded values", () => {
    const a = periodicWorley(0.0, 0.25, 8, 19);
    const b = periodicWorley(1.0, 0.25, 8, 19);
    assert.ok(Math.abs(a[0] - b[0]) < 1e-6);
    assert.ok(Math.abs(a[1] - b[1]) < 1e-6);
    assert.equal(a[2], b[2]);
    assert.ok(a[0] >= 0 && a[0] <= 1);
    assert.ok(a[1] >= 0 && a[1] <= 1);
  });
});

describe("meanLuma", () => {
  // Computes average perceived luminance and clamps dark or empty buffers to 16.
  it("computes average luminance and guards dark or empty inputs", () => {
    const bright = new Uint8Array([200, 200, 200, 255, 100, 100, 100, 255]);
    assert.ok(Math.abs(meanLuma(bright) - 150) < 0.5);
    assert.equal(meanLuma(new Uint8Array([0, 0, 0, 255])), 16);
    assert.equal(meanLuma(new Uint8Array(0)), 16);
  });
});

describe("compositeTerrainAtlas", () => {
  // Composites a 4x2 packed atlas deterministically with distinct layer albedo and roughness.
  it("builds a deterministic 4x2 atlas with physical per-layer albedo and roughness", () => {
    const scans = { plaster: makeFakeScan(16, 17), fabric: makeFakeScan(16, 73) };
    const a = compositeTerrainAtlas(scans, 16);
    const b = compositeTerrainAtlas(scans, 16);

    assert.equal(TERRAIN_LAYER_SPECS.length, 8);
    assert.equal(a.width, 64);
    assert.equal(a.height, 32);
    assert.equal(a.albedo.length, 64 * 32 * 4);
    assert.equal(a.surface.length, 64 * 32 * 4);
    assert.deepEqual(a.albedo, b.albedo);
    assert.deepEqual(a.surface, b.surface);

    const tileMean = (buf, layer, ch) => {
      const x0 = (layer & 3) * 16;
      const y0 = (layer >> 2) * 16;
      let sum = 0;
      for (let y = 0; y < 16; y++) {
        for (let x = 0; x < 16; x++) {
          sum += buf[((y0 + y) * 64 + (x0 + x)) * 4 + ch];
        }
      }
      return sum / 256;
    };

    // Snow tile is much brighter than grass or wet soil; wet soil is glossier than dry ridge.
    assert.ok(tileMean(a.albedo, 5, 0) > tileMean(a.albedo, 0, 0) + 100);
    assert.ok(tileMean(a.surface, 6, 2) < tileMean(a.surface, 7, 2) - 100);
    // Grass green channel dominates red and blue.
    assert.ok(tileMean(a.albedo, 0, 1) > tileMean(a.albedo, 0, 0));
    assert.ok(tileMean(a.albedo, 0, 1) > tileMean(a.albedo, 0, 2));
  });

  // Falls back to the plaster scan when the optional fabric scan is omitted.
  it("falls back cleanly when fabric scan is absent", () => {
    const scans = { plaster: makeFakeScan(8, 5) };
    const atlas = compositeTerrainAtlas(scans, 8);
    assert.equal(atlas.width, 32);
    assert.equal(atlas.height, 16);
    assert.equal(atlas.detail.width, 8);
  });
});

describe("compositeLayerInto", () => {
  // Writes only the targeted tile region without disturbing neighboring tiles.
  it("writes only the requested tile slot in the shared buffers", () => {
    const scans = { plaster: makeFakeScan(8, 11), fabric: makeFakeScan(8, 41) };
    const ts = 8;
    const w = ts * 4;
    const albedo = new Uint8Array(w * ts * 2 * 4);
    const surface = new Uint8Array(w * ts * 2 * 4);
    const buf = () => new Float32Array(ts * ts);
    compositeLayerInto(
      2, scans, ts, w, albedo, surface, 1 / meanLuma(scans.plaster.albedo.data),
      1 / meanLuma(scans.fabric.albedo.data), buf(), buf(), buf(), buf(), buf(),
    );
    // Layer 0 (top-left) stays untouched while layer 2 (col 2, row 0) is populated.
    assert.equal(albedo[3], 0);
    assert.ok(albedo[(2 * ts) * 4 + 3] > 0);
    assert.ok(surface[(2 * ts) * 4 + 3] > 0);
  });
});

describe("streamTerrainScannedAtlas", () => {
  // Returns null cleanly when executor uploadTexture or fetch is unavailable.
  it("returns null when fetch or executor uploadTexture is missing", async () => {
    assert.equal(await streamTerrainScannedAtlas(null, {}), null);
    assert.equal(await streamTerrainScannedAtlas({}, { fetchImpl: null }), null);
  });

  // Skips network fetches for non-http file URLs when using default global fetch.
  it("skips non-http file URLs with default fetch", async () => {
    const uploads = [];
    const exec = { uploadTexture: (...a) => uploads.push(a) };
    const res = await streamTerrainScannedAtlas(exec, {
      baseUrl: new URL("../assets/materials/", import.meta.url),
    });
    assert.equal(res, null);
    assert.equal(uploads.length, 0);
  });

  // Keeps Rust procedural atlas intact when fetch fails or aborts.
  it("returns null gracefully when fetch rejects or signal is aborted", async () => {
    const uploads = [];
    const exec = { uploadTexture: (...a) => uploads.push(a) };
    const res = await streamTerrainScannedAtlas(exec, {
      baseUrl: new URL("https://example.test/assets/materials/"),
      fetchImpl: async () => { throw new Error("offline"); },
    });
    assert.equal(res, null);
    assert.equal(uploads.length, 0);
  });
});

describe("uploadSceneTexturesPreservingAtlas", () => {
  // Uploads every scene texture when no scanned terrain atlas slots are locked.
  it("uploads all scene textures when no atlas slots are locked", () => {
    const uploads = [];
    const sim = {
      textures: () => [
        { id: 0, width: 4, height: 2, pixels: new Uint8Array(32), srgb: true },
        { id: 3, width: 8, height: 8, pixels: new Uint8Array(256), srgb: false },
      ],
    };
    const exec = { uploadTexture: (...a) => uploads.push(a) };
    const ids = uploadSceneTexturesPreservingAtlas(sim, exec);
    assert.deepEqual(ids, [0, 3]);
    assert.equal(uploads.length, ids.length);
  });

  // Skips locked scanned terrain atlas slots while uploading dynamic demo textures.
  it("preserves locked scanned terrain atlas slots and uploads dynamic textures", () => {
    const uploads = [];
    const sim = {
      textures: () => [
        { id: 0, width: 4, height: 2, pixels: new Uint8Array(32), srgb: true },
        { id: 1, width: 4, height: 2, pixels: new Uint8Array(32), srgb: false },
        { id: 2, width: 4, height: 4, pixels: new Uint8Array(64), srgb: false },
        { id: 3, width: 8, height: 8, pixels: new Uint8Array(256), srgb: true },
      ],
    };
    const exec = {
      _scannedTerrainAtlasIds: new Set([0, 1, 2]),
      uploadTexture: (...a) => uploads.push(a),
    };
    const ids = uploadSceneTexturesPreservingAtlas(sim, exec);
    assert.deepEqual(ids, [3]);
    assert.equal(uploads.length, ids.length);
  });

  // Target acceptance test outdoor_demo_interaction_frame_ms_p95: drives real layered-clipmap WASM orbit + frame cycles across outdoor demos and pins p95 interaction frame encode <= 16.7 ms.
  it("outdoor_demo_interaction_frame_ms_p95", async () => {
    const demos = [
      ["simbiguity_lava_wasm.wasm", loadLava, "channel"],
      ["simbiguity_avalanche_wasm.wasm", loadAvalanche, "dry"],
      ["simbiguity_hurricanes_wasm.wasm", loadHurricanes, "orbit"],
      ["simbiguity_wind_wasm.wasm", loadWind, "ridge"],
      ["simbiguity_glaciers_wasm.wasm", loadGlaciers, "grow"],
      ["simbiguity_aeolian_wasm.wasm", loadAeolian, "barchans"],
    ];
    const frameHost = await loadFrameHost(await readFile(path.join(PKG_DIR, "simbiguity_frame_wasm.wasm")));
    const frameCosts = [];
    for (const [wasmName, loader, preset] of demos) {
      const wasmBytes = await readFile(path.join(PKG_DIR, wasmName));
      const engine = await loader(wasmBytes);
      const sim = loader === loadGlaciers ? engine.scene(preset, frameHost) : engine.scene(preset);
      // Warm initial upload and encode so steady-state orbit interaction cost is measured.
      const warmupWords = sim.frame(640, 480);
      assert.ok(warmupWords.length > 0, `${wasmName} must emit draw commands`);
      for (let i = 0; i < 12; i++) {
        const t0 = performance.now();
        sim.orbit(0.05, 0.01 * (i % 2 === 0 ? 1 : -1));
        const words = sim.frame(640, 480);
        frameCosts.push(performance.now() - t0);
        assert.ok(words.length > 0, `${wasmName} orbit frame ${i} must emit draw commands`);
      }
      sim.free();
    }
    const sorted = frameCosts.slice().sort((a, b) => a - b);
    const p95 = sorted[Math.floor(sorted.length * 0.95)];
    assert.ok(
      p95 <= 16.7,
      `expected outdoor_demo_interaction_frame_ms_p95 <= 16.7 ms, got ${p95.toFixed(3)} ms`,
    );
  });
});
