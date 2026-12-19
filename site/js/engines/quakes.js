// quakes.js — browser ES module wrapper for simbiguity_quakes_wasm.wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";
import { QuakesBridge } from "../quakes-bridge.js";
import { EXPORTS } from "./quakes.exports.js";
import { wrapWorkerQuakesBridge } from "./quakes-worker.js";

export { EXPORTS };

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

/** Decodes the 24-element `Float64Array` summary readouts buffer. */
export function decodeReadouts(buf) {
  const code = Math.round(buf[0] ?? 0);
  if (code === 0) {
    const blockCount = Math.round(buf[3] ?? 1);
    if (blockCount <= 1) {
      return {
        sceneCode: 0,
        steps: Math.round(buf[1] ?? 0),
        timeS: buf[2] ?? 0,
        blockCount: 1,
        driverPos: buf[4] ?? 0,
        springForce: buf[5] ?? 0,
        staticFriction: buf[6] ?? 2.4,
        dynamicFriction: buf[7] ?? 1.0,
        stiffness: buf[8] ?? 4.0,
        driverVelocity: buf[9] ?? 0.28,
        slipCount: Math.round(buf[10] ?? 0),
        theoryStickPeriod: buf[11] ?? 0,
        measuredStickPeriod: buf[12] ?? 0,
        periodRatio: buf[13] ?? 0,
        lastSlipDistance: buf[14] ?? 0,
        slipping: (buf[15] ?? 0) > 0.5,
        lastFullPeriod: buf[16] ?? 0,
        theorySlipDuration: buf[17] ?? 0,
      };
    }
    return {
      sceneCode: 0,
      steps: Math.round(buf[1] ?? 0),
      timeS: buf[2] ?? 0,
      blockCount,
      driverPos: buf[4] ?? 0,
      maxForce: buf[5] ?? 0,
      staticFriction: buf[6] ?? 2.2,
      dynamicFriction: buf[7] ?? 0.85,
      coilStiffness: buf[8] ?? 6.0,
      driverVelocity: buf[9] ?? 0.18,
      eventCount: Math.round(buf[10] ?? 0),
      lastMagnitude: buf[11] ?? 0,
      lastRuptureBlocks: Math.round(buf[12] ?? 0),
      slippingBlocks: Math.round(buf[13] ?? 0),
      lastTotalSlip: buf[14] ?? 0,
      slipping: (buf[15] ?? 0) > 0.5,
    };
  }
  if (code === 1) {
    return {
      sceneCode: 1,
      steps: Math.round(buf[1] ?? 0),
      years: buf[2] ?? 0,
      totalEvents: Math.round(buf[3] ?? 0),
      catalogSize: Math.round(buf[4] ?? 0),
      alpha: buf[5] ?? 0.2,
      akiB: buf[6] ?? 0,
      akiBError: buf[7] ?? 0,
      fitB: buf[8] ?? 0,
      fitIntercept: buf[9] ?? 0,
      fitR2: buf[10] ?? 0,
      fitSpan: buf[11] ?? 0,
      maxMagnitude: buf[12] ?? 0,
      lastMagnitude: buf[13] ?? 0,
      lastRuptureCells: Math.round(buf[14] ?? 0),
      lastEpicentreX: buf[15] ?? 0,
      lastEpicentreY: buf[16] ?? 0,
      eventsPerStep: Math.round(buf[17] ?? 20),
      totalStress: buf[18] ?? 0,
    };
  }
  if (code === 2) {
    return {
      sceneCode: 2,
      steps: Math.round(buf[1] ?? 0),
      timeS: buf[2] ?? 0,
      trueX: buf[3] ?? 0,
      trueY: buf[4] ?? 0,
      magnitude: buf[5] ?? 6.0,
      vpKmS: buf[6] ?? 6.0,
      vsKmS: buf[7] ?? 3.5,
      estX: buf[8] ?? NaN,
      estY: buf[9] ?? NaN,
      rmsKm: buf[10] ?? NaN,
      windowS: buf[11] ?? 60.0,
      momentNm: buf[12] ?? 0,
    };
  }
  return {
    sceneCode: code,
    steps: Math.round(buf[1] ?? 0),
    timeS: buf[2] ?? 0,
    magnitude: buf[3] ?? 6.0,
    vpKmS: buf[4] ?? 6.0,
    vsKmS: buf[5] ?? 3.5,
    windowS: buf[6] ?? (code === 4 ? 45.0 : 90.0),
    momentNm: buf[7] ?? 0,
    epiX: buf[8] ?? -10.0,
    epiY: buf[9] ?? 0.0,
    depthKm: buf[10] ?? 10.0,
    sFreqHz: buf[11] ?? 1.6,
    peakDrift2: buf[12] ?? 0,
    peakDrift6: buf[13] ?? 0,
    peakDrift20: buf[14] ?? 0,
    curDrift2: buf[15] ?? 0,
    curDrift6: buf[16] ?? 0,
    curDrift20: buf[17] ?? 0,
  };
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;
  const view = new QuakesBridge(wasm);

  const snapshot = () => {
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
  };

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
    setTimeScale(scale) {
      view.setTimeScale(scale);
    },
    setVisualGain(gain) {
      view.setVisualGain(gain);
    },
    orbit(dYaw, dPitch) {
      view.orbit(dYaw, dPitch);
    },
    zoom(factor) {
      view.zoom(factor);
    },
    setCamera(tx, ty, tz, yaw, pitch, distance) {
      view.setCamera(tx, ty, tz, yaw, pitch, distance);
    },
    pick(ndcX, ndcY) {
      return view.pick(ndcX, ndcY);
    },
    meshVersion() {
      return view.meshVersion();
    },
    textureVersion() {
      return view.textureVersion();
    },
    meshes() {
      return view.meshes();
    },
    textures() {
      return view.textures();
    },
    frame(width, height) {
      return view.frame(width, height);
    },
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
