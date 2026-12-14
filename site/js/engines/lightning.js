import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "lightning";
export const EXPORT_PREFIX = "lightning_";
export const ABI_VERSION = 1;

export const SCENE_CODES = Object.freeze({
  storm: 0,
  rod: 1,
  eta: 2,
  lichtenberg: 3,
});

export const EXPORTS = Object.freeze([
  "lightning_abi_version",
  "lightning_cell_size",
  "lightning_envelope_len",
  "lightning_envelope_ptr",
  "lightning_height",
  "lightning_last_error_len",
  "lightning_last_error_ptr",
  "lightning_new",
  "lightning_potentials_ptr",
  "lightning_readouts_len",
  "lightning_readouts_ptr",
  "lightning_run_batch",
  "lightning_segments_count",
  "lightning_segments_ptr",
  "lightning_set_params",
  "lightning_step",
  "lightning_strike",
  "lightning_structures_count",
  "lightning_structures_ptr",
  "lightning_width",
]);

/** Decodes the flat 16-element `Float64Array` summary readouts buffer. */
export function decodeReadouts(buf) {
  return {
    eta: buf[0] ?? 2.0,
    segmentCount: Math.round(buf[1] ?? 0),
    mainChannelSegments: Math.round(buf[2] ?? 0),
    strikeX: buf[3] ?? 0,
    strikeY: buf[4] ?? 0,
    contacted: (buf[5] ?? 0) > 0.5,
    struckStructureId: Math.round(buf[6] ?? -1),
    fractalDimension: buf[7] ?? 1.0,
    fractalR2: buf[8] ?? 0,
    thunderDelayS: buf[9] ?? 0,
    thunderDurationS: buf[10] ?? 0,
    houseProtected: (buf[11] ?? 0) > 0.5,
    totalStrikes: Math.round(buf[12] ?? 0),
    primaryTargetHits: Math.round(buf[13] ?? 0),
    rodHeight: buf[14] ?? 18,
    sphereRadius: buf[15] ?? 45,
  };
}

/** Resolves a scene name (`storm`, `rod`, `eta`, `lichtenberg`) to its WASM scene code. */
export function sceneCodeFor(scene) {
  if (typeof scene === "number" && Number.isInteger(scene) && scene >= 0 && scene <= 3) {
    return scene;
  }
  const code = SCENE_CODES[scene];
  if (code === undefined) {
    throw new Error(`unknown lightning scene: ${String(scene)}`);
  }
  return code;
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;

  const check = (ok) => {
    if (ok === 0) throw new Error(bridge.lastError() || "lightning bridge error");
  };

  const snapshot = () => {
    const width = wasm.lightning_width() | 0;
    const height = wasm.lightning_height() | 0;
    const count = width * height;
    const cellSize = wasm.lightning_cell_size();
    const potentials =
      count > 0 ? bridge.f64(wasm.lightning_potentials_ptr(), count).slice() : new Float64Array(0);
    const segCount = wasm.lightning_segments_count() | 0;
    const segments =
      segCount > 0
        ? bridge.f64(wasm.lightning_segments_ptr(), segCount * 6).slice()
        : new Float64Array(0);
    const envLen = wasm.lightning_envelope_len() | 0;
    const envelope =
      envLen > 0
        ? bridge.f64(wasm.lightning_envelope_ptr(), envLen).slice()
        : new Float64Array(0);
    const structCount = wasm.lightning_structures_count() | 0;
    const structures =
      structCount > 0
        ? bridge.f64(wasm.lightning_structures_ptr(), structCount * 4).slice()
        : new Float64Array(0);
    const rLen = wasm.lightning_readouts_len() | 0;
    const readouts = decodeReadouts(
      rLen > 0 ? bridge.f64(wasm.lightning_readouts_ptr(), rLen) : new Float64Array(16),
    );
    return {
      width,
      height,
      cellSize,
      potentials,
      segments,
      segmentCount: segCount,
      envelope,
      structures,
      structureCount: structCount,
      readouts,
    };
  };

  return {
    bridge,
    createScene({
      scene = "storm",
      eta = 2.0,
      seed = 42,
      rodHeight = 18.0,
      sphereRadius = 45.0,
      listenerDist = 1029.0,
    } = {}) {
      const code = sceneCodeFor(scene);
      check(wasm.lightning_new(code, eta, seed >>> 0, rodHeight, sphereRadius, listenerDist));
      return snapshot();
    },
    strike(seed) {
      check(wasm.lightning_strike(seed >>> 0));
      return snapshot();
    },
    runBatch(count = 20) {
      check(wasm.lightning_run_batch(count >>> 0));
      return snapshot();
    },
    step(steps = 20) {
      check(wasm.lightning_step(steps >>> 0));
      return snapshot();
    },
    setParams({ eta = 2.0, rodHeight = 18.0, sphereRadius = 45.0, listenerDist = 1029.0 } = {}) {
      check(wasm.lightning_set_params(eta, rodHeight, sphereRadius, listenerDist));
      return snapshot();
    },
    snapshot,
  };
}

export function lightningFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadLightning(
  url = new URL("../../pkg/simbiguity_lightning_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
