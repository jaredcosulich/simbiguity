import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./rivers.exports.js";

export { EXPORTS };

export const ENGINE = "rivers";
export const EXPORT_PREFIX = "rivers_";
export const ABI_VERSION = 1;

export const SCENE_CODES = Object.freeze({
  valley: 0,
  "dam-break": 1,
  weir: 2,
  basin: 3,
});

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

  const mesh = (id) => {
    const vLen = wasm.rivers_mesh_vertices_len(id) | 0;
    const iLen = wasm.rivers_mesh_indices_len(id) | 0;
    const sLen = wasm.rivers_mesh_surface_len(id) | 0;
    return {
      id,
      vertices: vLen > 0 ? bridge.f32(wasm.rivers_mesh_vertices_ptr(id), vLen) : new Float32Array(0),
      indices: iLen > 0 ? bridge.u32(wasm.rivers_mesh_indices_ptr(id), iLen) : new Uint32Array(0),
      surface: sLen > 0 ? bridge.f32(wasm.rivers_mesh_surface_ptr(id), sLen) : new Float32Array(0),
    };
  };

  const meshes = () => {
    const count = wasm.rivers_mesh_count() | 0;
    const out = [];
    for (let id = 0; id < count; id++) {
      out.push(mesh(id));
    }
    return out;
  };

  const textures = () => {
    const count = wasm.rivers_texture_count() | 0;
    const out = [];
    for (let id = 0; id < count; id++) {
      const width = wasm.rivers_texture_width(id) >>> 0;
      const height = wasm.rivers_texture_height(id) >>> 0;
      const srgb = (wasm.rivers_texture_srgb(id) | 0) === 1;
      const len = wasm.rivers_texture_len(id) | 0;
      const pixels = len > 0 ? bridge.u8(wasm.rivers_texture_ptr(id), len) : new Uint8Array(0);
      out.push({ id, width, height, srgb, pixels });
    }
    return out;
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
    setOverlay(overlay) {
      check(wasm.rivers_set_overlay(overlay === "froude" ? 1 : 0));
    },
    orbit(dYaw, dPitch) {
      wasm.rivers_orbit(dYaw, dPitch);
    },
    zoom(factor) {
      wasm.rivers_zoom(factor);
    },
    setCamera(yaw, pitch, distance) {
      wasm.rivers_set_camera(yaw, pitch, distance);
    },
    clickTerrain(px, py, width, height) {
      const hit = wasm.rivers_click_terrain(px, py, width, height) === 1;
      return hit ? snapshot() : null;
    },
    meshVersion() {
      return wasm.rivers_mesh_version() >>> 0;
    },
    waterMeshVersion() {
      return wasm.rivers_water_mesh_version() >>> 0;
    },
    terrainVersion() {
      return wasm.rivers_terrain_version() >>> 0;
    },
    textureVersion() {
      return wasm.rivers_texture_version() >>> 0;
    },
    waterMeshId() {
      return Math.max(0, (wasm.rivers_mesh_count() | 0) - 1);
    },
    fingerprint() {
      return wasm.rivers_fingerprint();
    },
    mesh,
    meshes,
    textures,
    renderFrame(width, height) {
      const len = wasm.rivers_render_frame(width, height) >>> 0;
      if (len === 0) return new Uint32Array(0);
      return bridge.u32(wasm.rivers_commands_ptr(), len);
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
