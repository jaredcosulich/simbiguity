import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "rivers";
export const EXPORT_PREFIX = "rivers_";
export const ABI_VERSION = 1;

export const SCENE_CODES = Object.freeze({
  valley: 0,
  "dam-break": 1,
  weir: 2,
  basin: 3,
});

export const EXPORTS = Object.freeze([
  "rivers_abi_version",
  "rivers_bed_ptr",
  "rivers_breach_dam",
  "rivers_cell_size",
  "rivers_depth_ptr",
  "rivers_froude_ptr",
  "rivers_height",
  "rivers_last_error_len",
  "rivers_last_error_ptr",
  "rivers_new",
  "rivers_readouts_len",
  "rivers_readouts_ptr",
  "rivers_set_manning",
  "rivers_set_rain",
  "rivers_set_weir",
  "rivers_step",
  "rivers_vx_ptr",
  "rivers_vz_ptr",
  "rivers_width",
]);

/** Decodes the flat 10-element `Float64Array` summary readouts buffer. */
export function decodeReadouts(buf) {
  return {
    time: buf[0] ?? 0,
    maxDepth: buf[1] ?? 0,
    maxSpeed: buf[2] ?? 0,
    maxFroude: buf[3] ?? 0,
    waterVolume: buf[4] ?? 0,
    wetFraction: buf[5] ?? 0,
    outletDischarge: buf[6] ?? 0,
    manningN: buf[7] ?? 0.03,
    rainMmHr: buf[8] ?? 0,
    structureValue: buf[9] ?? 0,
  };
}

/** Resolves a scene name (`valley`, `dam-break`, `weir`, `basin`) to its WASM scene code. */
export function sceneCodeFor(scene) {
  if (typeof scene === "number" && Number.isInteger(scene) && scene >= 0 && scene <= 3) {
    return scene;
  }
  const code = SCENE_CODES[scene];
  if (code === undefined) {
    throw new Error(`unknown river scene: ${String(scene)}`);
  }
  return code;
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;

  const check = (ok) => {
    if (ok === 0) throw new Error(bridge.lastError() || "rivers bridge error");
  };

  const snapshot = () => {
    const width = wasm.rivers_width() | 0;
    const height = wasm.rivers_height() | 0;
    const count = width * height;
    const cellSize = wasm.rivers_cell_size();
    const bed = count > 0 ? bridge.f64(wasm.rivers_bed_ptr(), count).slice() : new Float64Array(0);
    const depth = count > 0 ? bridge.f64(wasm.rivers_depth_ptr(), count).slice() : new Float64Array(0);
    const vx = count > 0 ? bridge.f64(wasm.rivers_vx_ptr(), count).slice() : new Float64Array(0);
    const vz = count > 0 ? bridge.f64(wasm.rivers_vz_ptr(), count).slice() : new Float64Array(0);
    const froude = count > 0 ? bridge.f64(wasm.rivers_froude_ptr(), count).slice() : new Float64Array(0);
    const rLen = wasm.rivers_readouts_len() | 0;
    const readouts = decodeReadouts(rLen > 0 ? bridge.f64(wasm.rivers_readouts_ptr(), rLen) : new Float64Array(10));
    return { width, height, cellSize, bed, depth, vx, vz, froude, readouts };
  };

  return {
    bridge,
    createScene({
      scene = "valley",
      manningN = 0.03,
      rainMmHr = 0,
      damBroken = false,
      weirHeight = 0,
    } = {}) {
      const code = sceneCodeFor(scene);
      check(wasm.rivers_new(code, manningN, rainMmHr, damBroken ? 1 : 0, weirHeight));
      return snapshot();
    },
    step(steps = 1, dt = 0.05) {
      check(wasm.rivers_step(steps, dt));
      return snapshot();
    },
    breachDam() {
      check(wasm.rivers_breach_dam());
      return snapshot();
    },
    setRain(rainMmHr) {
      check(wasm.rivers_set_rain(rainMmHr));
      return snapshot();
    },
    setWeir(weirHeight) {
      check(wasm.rivers_set_weir(weirHeight));
      return snapshot();
    },
    setManning(manningN) {
      check(wasm.rivers_set_manning(manningN));
      return snapshot();
    },
    snapshot,
  };
}

export function riversFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadRivers(
  url = new URL("../../pkg/simbiguity_rivers_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
