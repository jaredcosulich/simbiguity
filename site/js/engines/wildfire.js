import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./wildfire.exports.js";

export { EXPORTS };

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
    orbit(dYaw, dPitch) {
      check(wasm.wildfire_orbit_camera(dYaw, dPitch));
    },
    zoom(factor) {
      check(wasm.wildfire_zoom_camera(factor));
    },
    pick(sx, sy, w, h) {
      const hit = wasm.wildfire_pick(sx, sy, w, h);
      return hit ? { xM: wasm.wildfire_pick_x(), zM: wasm.wildfire_pick_z() } : null;
    },
    encode(width, height) {
      const words = wasm.wildfire_render_frame(width, height);
      const ptr = wasm.wildfire_commands_ptr();
      return bridge.u32(ptr, words);
    },
    fingerprint() {
      return wasm.wildfire_fingerprint();
    },
    textureCount: () => wasm.wildfire_texture_count(),
    textureWidth: (id) => wasm.wildfire_texture_width(id),
    textureHeight: (id) => wasm.wildfire_texture_height(id),
    textureSrgb: (id) => wasm.wildfire_texture_srgb(id) !== 0,
    texturePixels(id) {
      const ptr = wasm.wildfire_texture_pixels_ptr(id);
      const len = wasm.wildfire_texture_pixels_len(id);
      return bridge.u8(ptr, len);
    },
    meshVersion: () => wasm.wildfire_mesh_version(),
    meshCount: () => wasm.wildfire_mesh_count(),
    meshVertices(id) {
      const ptr = wasm.wildfire_mesh_vertices_ptr(id);
      const len = wasm.wildfire_mesh_vertices_len(id);
      return bridge.f32(ptr, len);
    },
    meshIndices(id) {
      const ptr = wasm.wildfire_mesh_indices_ptr(id);
      const len = wasm.wildfire_mesh_indices_len(id);
      return bridge.u32(ptr, len);
    },
    meshSurface(id) {
      const ptr = wasm.wildfire_mesh_surface_ptr(id);
      const len = wasm.wildfire_mesh_surface_len(id);
      return bridge.f32(ptr, len);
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
