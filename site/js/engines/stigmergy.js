// stigmergy.js — browser ES module wrapper for simbiguity_stigmergy_wasm.wasm.

import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "stigmergy";
export const EXPORT_PREFIX = "stigmergy_";
export const ABI_VERSION = 1;

export const SCENE_CODES = Object.freeze({
  "double-bridge": 0,
  foraging: 1,
  "slime-mould": 2,
  maze: 3,
});

export const EXPORTS = Object.freeze([
  "stigmergy_abi_version",
  "stigmergy_agents_count",
  "stigmergy_agents_ptr",
  "stigmergy_fingerprint",
  "stigmergy_height",
  "stigmergy_last_error_len",
  "stigmergy_last_error_ptr",
  "stigmergy_markers_count",
  "stigmergy_markers_ptr",
  "stigmergy_move_food",
  "stigmergy_new",
  "stigmergy_obstacles_ptr",
  "stigmergy_paint_obstacle",
  "stigmergy_readouts_len",
  "stigmergy_readouts_ptr",
  "stigmergy_set_params",
  "stigmergy_step",
  "stigmergy_trail_a_ptr",
  "stigmergy_trail_b_len",
  "stigmergy_trail_b_ptr",
  "stigmergy_tubes_count",
  "stigmergy_tubes_ptr",
  "stigmergy_width",
]);

/** Resolves a scene name (`double-bridge`, `foraging`, `slime-mould`, `maze`) to its numeric code. */
export function sceneCodeFor(scene) {
  if (typeof scene === "number" && Number.isInteger(scene) && scene >= 0 && scene <= 3) {
    return scene;
  }
  const code = SCENE_CODES[scene];
  if (code === undefined) {
    throw new Error(`unknown stigmergy scene: ${String(scene)}`);
  }
  return code;
}

/** Decodes the 16-element `Float64Array` summary readouts buffer. */
export function decodeReadouts(buf) {
  const code = Math.round(buf[0] ?? 0);
  if (code === 2) {
    return {
      sceneCode: code,
      steps: Math.round(buf[1] ?? 0),
      totalTrail: buf[2] ?? 0,
      peakTrail: buf[3] ?? 0,
      foodCount: Math.round(buf[4] ?? 0),
      evaporation: buf[10] ?? 0.08,
      sensorDistance: buf[11] ?? 5.0,
      agentCount: Math.round(buf[13] ?? 0),
    };
  }
  if (code === 3) {
    return {
      sceneCode: code,
      steps: Math.round(buf[1] ?? 0),
      activeLength: buf[2] ?? 0,
      shortestLength: buf[3] ?? 0,
      lengthRatio: buf[4] ?? 0,
      activeEdges: Math.round(buf[5] ?? 0),
      totalEdges: Math.round(buf[6] ?? 0),
      maxConductivity: buf[7] ?? 0,
      convergedLength: buf[8] ?? 0,
      mu: buf[9] ?? 1.0,
      gamma: buf[10] ?? 1.0,
    };
  }
  return {
    sceneCode: code,
    steps: Math.round(buf[1] ?? 0),
    shortBranchShare: buf[2] ?? 0.5,
    shortBranchAnts: Math.round(buf[3] ?? 0),
    longBranchAnts: Math.round(buf[4] ?? 0),
    foodDelivered: Math.round(buf[5] ?? 0),
    foodRemaining: buf[6] ?? 0,
    carryingCount: Math.round(buf[7] ?? 0),
    deneubourgPShort: buf[8] ?? 0.5,
    branchRatio: buf[9] ?? 2.0,
    evaporation: buf[10] ?? 0.015,
    foodTrailMass: buf[11] ?? 0,
    homeTrailMass: buf[12] ?? 0,
    agentCount: Math.round(buf[13] ?? 0),
    foodX: buf[14] ?? 78,
    foodZ: buf[15] ?? 24,
  };
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;

  const snapshot = () => {
    const width = wasm.stigmergy_width() >>> 0;
    const height = wasm.stigmergy_height() >>> 0;
    const cells = width * height;
    const trailA =
      cells > 0 ? bridge.f64(wasm.stigmergy_trail_a_ptr(), cells).slice() : new Float64Array(0);
    const bLen = wasm.stigmergy_trail_b_len() >>> 0;
    const trailB =
      bLen > 0 ? bridge.f64(wasm.stigmergy_trail_b_ptr(), bLen).slice() : new Float64Array(0);
    const obstacles =
      cells > 0 ? bridge.u8(wasm.stigmergy_obstacles_ptr(), cells).slice() : new Uint8Array(0);
    const agentCount = wasm.stigmergy_agents_count() >>> 0;
    const agents =
      agentCount > 0
        ? bridge.f64(wasm.stigmergy_agents_ptr(), agentCount * 4).slice()
        : new Float64Array(0);
    const markerCount = wasm.stigmergy_markers_count() >>> 0;
    const markers =
      markerCount > 0
        ? bridge.f64(wasm.stigmergy_markers_ptr(), markerCount * 5).slice()
        : new Float64Array(0);
    const tubeCount = wasm.stigmergy_tubes_count() >>> 0;
    const tubes =
      tubeCount > 0
        ? bridge.f64(wasm.stigmergy_tubes_ptr(), tubeCount * 7).slice()
        : new Float64Array(0);
    const rLen = wasm.stigmergy_readouts_len() >>> 0;
    const readouts = decodeReadouts(
      rLen > 0 ? bridge.f64(wasm.stigmergy_readouts_ptr(), rLen) : new Float64Array(16),
    );
    return {
      width,
      height,
      trailA,
      trailB,
      obstacles,
      agents,
      agentCount,
      markers,
      markerCount,
      tubes,
      tubeCount,
      readouts,
      fingerprint: wasm.stigmergy_fingerprint(),
    };
  };

  return {
    bridge,
    createScene({ scene = "double-bridge", ratio = 2.0, evap = 0.015, seed = 42 } = {}) {
      bridge.check(wasm.stigmergy_new(sceneCodeFor(scene), ratio, evap, seed >>> 0));
      return snapshot();
    },
    step(steps = 1) {
      bridge.check(wasm.stigmergy_step(steps >>> 0));
      return snapshot();
    },
    moveFood(x, z) {
      bridge.check(wasm.stigmergy_move_food(x, z));
      return snapshot();
    },
    paintObstacle(x, z, radius = 3.0, blocked = true) {
      bridge.check(wasm.stigmergy_paint_obstacle(x, z, radius, blocked ? 1 : 0));
      return snapshot();
    },
    clearObstacles() {
      bridge.check(wasm.stigmergy_paint_obstacle(0, 0, -1, 0));
      return snapshot();
    },
    setParams(param1, param2) {
      bridge.check(wasm.stigmergy_set_params(param1, param2));
      return snapshot();
    },
    snapshot,
  };
}

export function stigmergyFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadStigmergy(source, options) {
  const bridge = await loadBridge(
    source,
    { engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS },
    options,
  );
  return wrapBridge(bridge);
}
