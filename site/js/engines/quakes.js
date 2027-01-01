// quakes.js — browser ES module wrapper for simbiguity_quakes_wasm.wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";
import { QuakesBridge } from "../quakes-bridge.js";
import { EXPORTS } from "./quakes.exports.js";
import { decodeReadouts } from "./quakes-readouts.js";
import { wrapWorkerQuakesBridge } from "./quakes-worker.js";

export { EXPORTS, decodeReadouts };

export const ENGINE = "quakes";
export const EXPORT_PREFIX = "quakes_";
export const ABI_VERSION = 1;

export const SCENE_CODES = Object.freeze({
  block: 0,
  ofc: 1,
  triangulate: 2,
  waves: 3,
  town: 4,
});

/** Resolves a scene name (`block`, `ofc`, `triangulate`, `waves`, `town`) to its numeric code. */
export function sceneCodeFor(scene) {
  if (typeof scene === "number" && Number.isInteger(scene) && scene >= 0 && scene <= 4) {
    return scene;
  }
  const code = SCENE_CODES[scene];
  if (code === undefined) {
    throw new Error(`unknown quakes scene: ${String(scene)}`);
  }
  return code;
}

/** Copies the active scene's 2D readout, grid, seismogram, and building buffers from WASM memory. */
export function readQuakesSnapshot(bridge, wasm, view) {
  const rLen = wasm.quakes_readouts_len() >>> 0;
  const readouts = decodeReadouts(
    rLen > 0 ? bridge.f64(wasm.quakes_readouts_ptr(), rLen) : new Float64Array(24),
  );

  const blocksCount = wasm.quakes_blocks_count() >>> 0;
  const blocks =
    blocksCount > 0
      ? bridge.f64(wasm.quakes_blocks_ptr(), blocksCount * 5).slice()
      : new Float64Array(0);

  const historyLen = wasm.quakes_history_len() >>> 0;
  const history =
    historyLen > 0
      ? bridge.f64(wasm.quakes_history_ptr(), historyLen * 4).slice()
      : new Float64Array(0);

  const gridWidth = wasm.quakes_grid_width() >>> 0;
  const gridHeight = wasm.quakes_grid_height() >>> 0;
  const cells = gridWidth * gridHeight;
  const stress =
    cells > 0 ? bridge.f32(wasm.quakes_stress_ptr(), cells).slice() : new Float32Array(0);
  const rupture =
    cells > 0 ? bridge.f32(wasm.quakes_rupture_ptr(), cells).slice() : new Float32Array(0);

  const histBins = wasm.quakes_hist_bins() >>> 0;
  const histogram =
    histBins > 0
      ? bridge.f64(wasm.quakes_hist_ptr(), histBins * 3).slice()
      : new Float64Array(0);

  const stationsCount = wasm.quakes_stations_count() >>> 0;
  const stations =
    stationsCount > 0
      ? bridge.f64(wasm.quakes_stations_ptr(), stationsCount * 10).slice()
      : new Float64Array(0);

  const seismogramSamples = wasm.quakes_seismogram_samples() >>> 0;
  const totalSamples = stationsCount * seismogramSamples;
  const seismograms =
    totalSamples > 0
      ? bridge.f32(wasm.quakes_seismogram_ptr(), totalSamples).slice()
      : new Float32Array(0);

  const buildings = typeof wasm.quakes_buildings_len === "function" ? view.buildings() : [];

  return {
    readouts,
    blocksCount,
    blocks,
    historyLen,
    history,
    gridWidth,
    gridHeight,
    stress,
    rupture,
    histBins,
    histogram,
    stationsCount,
    stations,
    seismogramSamples,
    seismograms,
    buildings,
    fingerprint: wasm.quakes_fingerprint(),
  };
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;
  const view = new QuakesBridge(wasm);
  const snapshot = () => readQuakesSnapshot(bridge, wasm, view);

  return {
    bridge,
    view,
    createScene({ scene = "town", paramA = 6.0, paramB = 10.0, seed = 42 } = {}) {
      bridge.check(wasm.quakes_new(sceneCodeFor(scene), paramA, paramB, seed >>> 0));
      return snapshot();
    },
    step(steps = 1, dt = 1 / 30) {
      bridge.check(wasm.quakes_step(steps >>> 0, dt));
      return snapshot();
    },
    setParams(paramA, paramB, paramC = -1) {
      bridge.check(wasm.quakes_set_params(paramA, paramB, paramC));
      return snapshot();
    },
    dragDriver(value, isAbsolute = false) {
      bridge.check(wasm.quakes_drag_driver(value, isAbsolute ? 1 : 0));
      return snapshot();
    },
    triggerQuake(xKm, yKm, magnitude = -1) {
      bridge.check(wasm.quakes_trigger_quake(xKm, yKm, magnitude));
      return snapshot();
    },
    setStation(index, xKm, yKm) {
      bridge.check(wasm.quakes_set_station(index >>> 0, xKm, yKm));
      return snapshot();
    },
    setTimeScale(scale) { view.setTimeScale(scale); },
    setVisualGain(gain) { view.setVisualGain(gain); },
    orbit(dYaw, dPitch) { view.orbit(dYaw, dPitch); },
    zoom(factor) { view.zoom(factor); },
    setCamera(tx, ty, tz, yaw, pitch, distance) {
      view.setCamera(tx, ty, tz, yaw, pitch, distance);
    },
    pick(ndcX, ndcY) { return view.pick(ndcX, ndcY); },
    meshVersion() { return view.meshVersion(); },
    meshCount() { return view.meshCount(); },
    meshItemVersion(id) { return view.meshItemVersion(id); },
    meshAt(id) { return view.meshAt(id); },
    changedMeshes(seenVersions) { return view.changedMeshes(seenVersions); },
    textureVersion() { return view.textureVersion(); },
    textureCount() { return view.textureCount(); },
    textureItemVersion(id) { return view.textureItemVersion(id); },
    textureAt(id) { return view.textureAt(id); },
    changedTextures(seenVersions) { return view.changedTextures(seenVersions); },
    meshes() { return view.meshes(); },
    textures() { return view.textures(); },
    frame(width, height) { return view.frame(width, height); },
    snapshot,
  };
}

export function quakesFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadQuakes(source, options = {}) {
  const bridge = await loadBridge(
    source,
    { engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS },
    { ...options, adapter: "quakes" },
  );
  return bridge.isWorker ? wrapWorkerQuakesBridge(bridge) : wrapBridge(bridge);
}
