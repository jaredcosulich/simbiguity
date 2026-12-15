import { bridgeFromExports, loadBridge } from "./bridge.js";

export const ENGINE = "wildfire";
export const EXPORT_PREFIX = "wildfire_";
export const ABI_VERSION = 1;

export const PRESET_CODES = Object.freeze({
  landscape: 0,
  "flat-grass": 1,
  "wind-ellipse": 2,
  hillside: 3,
  "firebreak-hold": 4,
  "firebreak-breach": 5,
});

export const EXPORTS = Object.freeze([
  "wildfire_abi_version",
  "wildfire_arrival_ptr",
  "wildfire_burn_ptr",
  "wildfire_cell_size",
  "wildfire_cut_firebreak",
  "wildfire_drop_water",
  "wildfire_flame_ptr",
  "wildfire_fuel_ptr",
  "wildfire_height",
  "wildfire_heights_ptr",
  "wildfire_ignite",
  "wildfire_intensity_ptr",
  "wildfire_last_error_len",
  "wildfire_last_error_ptr",
  "wildfire_moisture_ptr",
  "wildfire_new",
  "wildfire_readouts_len",
  "wildfire_readouts_ptr",
  "wildfire_set_moisture",
  "wildfire_set_wind",
  "wildfire_step",
  "wildfire_width",
  "wildfire_wind_x_ptr",
  "wildfire_wind_z_ptr",
]);

/** Decodes the flat 12-element `Float64Array` summary readouts buffer. */
export function decodeReadouts(buf) {
  return {
    timeS: buf[0] ?? 0,
    peakSpreadRateMs: buf[1] ?? 0,
    peakIntensityKwM: buf[2] ?? 0,
    peakFlameLengthM: buf[3] ?? 0,
    affectedAreaHa: buf[4] ?? 0,
    burningCells: Math.round(buf[5] ?? 0),
    burnedCells: Math.round(buf[6] ?? 0),
    aspectRatio: buf[7] ?? 1,
    windSpeedMs: buf[8] ?? 0,
    midflameWindMs: buf[9] ?? 0,
    deadMoisturePct: buf[10] ?? 6,
    spotIgnitions: Math.round(buf[11] ?? 0),
  };
}

/** Resolves a preset name or integer code (`0..=5`) to its WASM preset code. */
export function presetCodeFor(preset) {
  if (typeof preset === "number" && Number.isInteger(preset) && preset >= 0 && preset <= 5) {
    return preset;
  }
  const code = PRESET_CODES[preset];
  if (code === undefined) {
    throw new Error(`unknown wildfire preset: ${String(preset)}`);
  }
  return code;
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;

  const check = (ok) => {
    if (ok === 0) throw new Error(bridge.lastError() || "wildfire bridge error");
  };

  const snapshot = () => {
    const width = wasm.wildfire_width() | 0;
    const height = wasm.wildfire_height() | 0;
    const count = width * height;
    const cellSize = wasm.wildfire_cell_size();
    const heights = count > 0 ? bridge.f64(wasm.wildfire_heights_ptr(), count).slice() : new Float64Array(0);
    const fuel = count > 0
      ? new Uint16Array(wasm.memory.buffer, wasm.wildfire_fuel_ptr(), count).slice()
      : new Uint16Array(0);
    const burn = count > 0 ? bridge.u8(wasm.wildfire_burn_ptr(), count).slice() : new Uint8Array(0);
    const flame = count > 0 ? bridge.f64(wasm.wildfire_flame_ptr(), count).slice() : new Float64Array(0);
    const intensity = count > 0 ? bridge.f64(wasm.wildfire_intensity_ptr(), count).slice() : new Float64Array(0);
    const arrival = count > 0 ? bridge.f64(wasm.wildfire_arrival_ptr(), count).slice() : new Float64Array(0);
    const windX = count > 0 ? bridge.f64(wasm.wildfire_wind_x_ptr(), count).slice() : new Float64Array(0);
    const windZ = count > 0 ? bridge.f64(wasm.wildfire_wind_z_ptr(), count).slice() : new Float64Array(0);
    const moisture = count > 0 ? bridge.f64(wasm.wildfire_moisture_ptr(), count).slice() : new Float64Array(0);
    const rLen = wasm.wildfire_readouts_len() | 0;
    const readouts = decodeReadouts(
      rLen > 0 ? bridge.f64(wasm.wildfire_readouts_ptr(), rLen) : new Float64Array(12),
    );
    return {
      width,
      height,
      cellSize,
      heights,
      fuel,
      burn,
      flame,
      intensity,
      arrival,
      windX,
      windZ,
      moisture,
      readouts,
    };
  };

  return {
    bridge,
    createScene({
      preset = "landscape",
      windSpeed = 7.0,
      windDir = 270.0,
      moisture = 0.06,
      fuel = 0,
    } = {}) {
      const code = presetCodeFor(preset);
      check(wasm.wildfire_new(code, windSpeed, windDir, moisture, fuel | 0));
      return snapshot();
    },
    step(steps = 1, dt = 1.0) {
      check(wasm.wildfire_step(steps | 0, dt));
      return snapshot();
    },
    setWind(speedMs, fromDeg) {
      check(wasm.wildfire_set_wind(speedMs, fromDeg));
      return snapshot();
    },
    setMoisture(dead1h) {
      check(wasm.wildfire_set_moisture(dead1h));
      return snapshot();
    },
    ignite(xM, zM) {
      check(wasm.wildfire_ignite(xM, zM));
      return snapshot();
    },
    cutFirebreak(x0M, z0M, x1M, z1M, halfWidthM = 6.0) {
      check(wasm.wildfire_cut_firebreak(x0M, z0M, x1M, z1M, halfWidthM));
      return snapshot();
    },
    dropWater(xM, zM, radiusM = 14.0, moistureBoost = 0.35) {
      check(wasm.wildfire_drop_water(xM, zM, radiusM, moistureBoost));
      return snapshot();
    },
    snapshot,
  };
}

export function wildfireFromExports(exports) {
  const bridge = bridgeFromExports(exports, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}

export async function loadWildfire(
  url = new URL("../../pkg/simbiguity_wildfire_wasm.wasm", import.meta.url),
) {
  const bridge = await loadBridge(url, {
    engine: ENGINE,
    abiVersion: ABI_VERSION,
    exports: EXPORTS,
  });
  return wrapBridge(bridge);
}
