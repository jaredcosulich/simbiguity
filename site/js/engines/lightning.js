import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./lightning.exports.js";

export { EXPORTS };

export const ENGINE = "lightning";
export const EXPORT_PREFIX = "lightning_";
export const ABI_VERSION = 1;

export const SCENE_CODES = Object.freeze({
  storm: 0,
  rod: 1,
  eta: 2,
  lichtenberg: 3,
});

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

function readSnapshot(bridge, wasm) {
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
    envLen > 0 ? bridge.f64(wasm.lightning_envelope_ptr(), envLen).slice() : new Float64Array(0);
  const structCount = wasm.lightning_structures_count() | 0;
  const structures =
    structCount > 0
      ? bridge.f64(wasm.lightning_structures_ptr(), structCount * 4).slice()
      : new Float64Array(0);
  const rLen = wasm.lightning_readouts_len() | 0;
  const readouts = decodeReadouts(
    rLen > 0 ? bridge.f64(wasm.lightning_readouts_ptr(), rLen) : new Float64Array(16),
  );
  const fractalDim3d =
    typeof wasm.lightning_fractal_dim_3d === "function"
      ? wasm.lightning_fractal_dim_3d()
      : readouts.fractalDimension;
  const fractalR23d =
    typeof wasm.lightning_fractal_r2_3d === "function"
      ? wasm.lightning_fractal_r2_3d()
      : readouts.fractalR2;
  const bolt3dSegments =
    typeof wasm.lightning_bolt_3d_segments === "function"
      ? wasm.lightning_bolt_3d_segments() | 0
      : segCount;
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
    readouts: {
      ...readouts,
      fractalDimension3d: fractalDim3d,
      fractalR23d,
      bolt3dSegments,
    },
  };
}

function wrapBridge(bridge) {
  const wasm = bridge.exports;

  const check = (ok) => {
    if (ok === 0) throw new Error(bridge.lastError() || "lightning bridge error");
  };

  const snapshot = () => readSnapshot(bridge, wasm);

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
    createSceneIncremental({
      scene = "storm",
      eta = 2.0,
      seed = 42,
      rodHeight = 18.0,
      sphereRadius = 45.0,
      listenerDist = 1029.0,
    } = {}) {
      const code = sceneCodeFor(scene);
      check(
        wasm.lightning_new_incremental(
          code,
          eta,
          seed >>> 0,
          rodHeight,
          sphereRadius,
          listenerDist,
        ),
      );
      return snapshot();
    },
    beginStrike(seed) {
      check(wasm.lightning_begin_strike(seed >>> 0));
      return snapshot();
    },
    /** Advances warm-started incremental growth by `steps` cells; returns `true` when complete. */
    stepGrowth(steps = 24) {
      const rc = wasm.lightning_step_growth(steps >>> 0);
      check(rc);
      return rc === 2;
    },
    growthDone() {
      return typeof wasm.lightning_growth_done === "function"
        ? wasm.lightning_growth_done() !== 0
        : true;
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
    setViewFlags({ showSphere = false, showField = false } = {}) {
      check(wasm.lightning_set_view_flags(showSphere ? 1 : 0, showField ? 1 : 0));
    },
    setFlashTime(timeS) {
      check(wasm.lightning_set_flash_time(timeS));
    },
    tick(dtS) {
      check(wasm.lightning_tick(dtS));
    },
    orbit(dYawRad, dPitchRad) {
      check(wasm.lightning_orbit_camera(dYawRad, dPitchRad));
    },
    zoom(factor) {
      check(wasm.lightning_zoom_camera(factor));
    },
    renderFrame(width, height) {
      const words = wasm.lightning_render_frame(width | 0, height | 0);
      const ptr = wasm.lightning_commands_ptr();
      return bridge.u32(ptr, words);
    },
    fingerprint() {
      return wasm.lightning_fingerprint();
    },
    meshVersion: () => wasm.lightning_mesh_version(),
    meshCount: () => wasm.lightning_mesh_count(),
    meshVertices(id) {
      const ptr = wasm.lightning_mesh_vertices_ptr(id);
      const len = wasm.lightning_mesh_vertices_len(id);
      return bridge.f32(ptr, len);
    },
    meshIndices(id) {
      const ptr = wasm.lightning_mesh_indices_ptr(id);
      const len = wasm.lightning_mesh_indices_len(id);
      return bridge.u32(ptr, len);
    },
    meshSurface(id) {
      const ptr = wasm.lightning_mesh_surface_ptr(id);
      const len = wasm.lightning_mesh_surface_len(id);
      return bridge.f32(ptr, len);
    },
    textureVersion: () => wasm.lightning_texture_version(),
    textureCount: () => wasm.lightning_texture_count(),
    textureWidth: (id) => wasm.lightning_texture_width(id),
    textureHeight: (id) => wasm.lightning_texture_height(id),
    textureSrgb: (id) => wasm.lightning_texture_srgb(id) !== 0,
    texturePixels(id) {
      const ptr = wasm.lightning_texture_pixels_ptr(id);
      const len = wasm.lightning_texture_pixels_len(id);
      return bridge.u8(ptr, len);
    },
    cloudVolume() {
      const size = wasm.lightning_cloud_volume_size() | 0;
      const len = wasm.lightning_cloud_volume_len() | 0;
      if (size <= 0 || len <= 0) return null;
      const ptr = wasm.lightning_cloud_volume_ptr();
      return { size, data: bridge.u8(ptr, len) };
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
  options = {},
) {
  const bridge = await loadBridge(
    url,
    {
      engine: ENGINE,
      abiVersion: ABI_VERSION,
      exports: EXPORTS,
    },
    {
      ...options,
      adapter: options?.worker ? "lightning" : undefined,
    },
  );
  if (bridge.isWorker) {
    return {
      isWorker: true,
      bridge,
      worker: bridge.client,
    };
  }
  return { ...wrapBridge(bridge), isWorker: false, worker: null };
}
