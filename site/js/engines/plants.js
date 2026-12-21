// plants.js — the browser API for simbiguity's botanical growth bridge.
//
//   const plants = await loadPlants("./simbiguity_plants_wasm.wasm");
//   const garden = plants.scene("field-oak"); // field-oak, crowded-stand, birch-seasons, autumn-maple

import { COMPETITION, FOREST_PRESETS, ForestStand, GardenScene, ROOT_MODES, SCENES, SPECIES } from "../plants-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./plants.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "plants";

/** The browser API version this module speaks (`plants_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the plants bridge. Passing `{ worker: true }`
 * runs the bridge inside a dedicated Web Worker (`sim-worker.js`) using
 * ping-pong transferable buffers when Web Workers are supported.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean, worker?: boolean, workerInstance?: object }} [options]
 */
export async function loadPlants(source, options = {}) {
  const bridge = await loadBridge(source, SPEC, { ...options, adapter: "forest" });
  return bridge.isWorker ? workerPlantsApi(bridge) : plantsApi(bridge);
}

/** The same API over exports you instantiated yourself. */
export function plantsFromExports(exports) {
  return plantsApi(bridgeFromExports(exports, SPEC));
}

function createWorkerForestStand(client, preset, seed) {
  let latest = null;
  let unsubState = null;

  const track = (snap) => {
    if (snap && snap.readouts) latest = snap;
    return snap;
  };

  unsubState = client.onState((entry) => {
    if (entry && entry.readouts) latest = entry;
  });

  return {
    isWorker: true,
    client,
    preset,
    seed,
    async init(opts = {}) {
      client.clearState();
      client.resetGpuAssets();
      return track(await client.cmd("create", { preset, seed, ...opts }));
    },
    async step(years = 1, opts = {}) {
      return track(await client.cmd("step", { years, ...opts }));
    },
    async setYear(year, opts = {}) {
      return track(await client.cmd("setYear", { year, ...opts }));
    },
    async setSeason(doy, tempC, opts = {}) {
      return track(await client.cmd("setSeason", { doy, tempC, ...opts }));
    },
    async setSunHour(sunHour, opts = {}) {
      return track(await client.cmd("setSunHour", { sunHour, ...opts }));
    },
    async setHillside(enabled, opts = {}) {
      return track(await client.cmd("setHillside", { enabled: Boolean(enabled), ...opts }));
    },
    textureBindings() {
      return latest?.textureBindings ?? [];
    },
    markStreamedBindings(bindings) {
      const ids = [];
      for (const b of bindings || []) ids.push(b.albedo, b.surface, b.detail);
      client.markStreamedTextureIds(ids);
    },
    async setCamera(yaw, pitch, distance, targetY, opts = {}) {
      return track(await client.cmd("setCamera", { yaw, pitch, distance, targetY, ...opts }));
    },
    async orbit(dYaw, dPitch, opts = {}) {
      return track(await client.cmd("orbit", { dYaw, dPitch, ...opts }));
    },
    async zoom(factor, opts = {}) {
      return track(await client.cmd("zoom", { factor, ...opts }));
    },
    async storm(cx, cz, radius, severity = 0.95, opts = {}) {
      return track(await client.cmd("storm", { cx, cz, radius, severity, ...opts }));
    },
    async disturbRect(ix0, iz0, ix1, iz1, opts = {}) {
      return track(await client.cmd("disturbRect", { ix0, iz0, ix1, iz1, ...opts }));
    },
    async fellAt(x, z, opts = {}) {
      const res = track(await client.cmd("fellAt", { x, z, ...opts }));
      return res?.felled ?? 0;
    },
    async encode(width, height) {
      return track(await client.cmd("encode", { width, height }));
    },
    async pick(ndcX, ndcY) {
      const res = await client.cmd("pick", { ndcX, ndcY });
      return res?.hit ?? null;
    },
    async inspectTree(treeId) {
      const res = await client.cmd("inspectTree", { treeId });
      return res?.info ?? null;
    },
    async fingerprint() {
      const res = await client.cmd("fingerprint");
      return res?.fingerprint ?? 0n;
    },
    sendInput(input, opts) { client.sendInput(input, opts); },
    startLoop(opts) { return client.startLoop(opts); },
    stopLoop() { return client.stopLoop(); },
    onState(fn) { return client.onState(fn); },
    onLoopDone(fn) { return client.onLoopDone(fn); },
    sample(nowMs, opts) { return client.sample(nowMs, opts); },
    latest() { return client.latest(); },
    flushGpuAssets(exec) { return client.flushGpuAssets(exec); },
    stats() { return client.stats(); },
    readouts() { return latest?.readouts ?? null; },
    instances() { return latest?.buffers?.instances ?? new Float32Array(0); },
    history() { return latest?.buffers?.history ?? new Float32Array(0); },
    frame() { return latest?.commands ?? new Uint32Array(0); },
    fingerprintHex() { return latest?.fingerprintHex ?? ""; },
    free() {
      if (unsubState) { unsubState(); unsubState = null; }
      client.clearState();
      client.resetGpuAssets();
      void client.cmd("free").catch(() => {});
    },
  };
}

function workerPlantsApi(bridge) {
  return {
    isWorker: true,
    bridge,
    SCENES,
    SPECIES,
    COMPETITION,
    ROOT_MODES,
    FOREST_PRESETS,
    forest: (which = "succession", { seed = 42 } = {}) =>
      createWorkerForestStand(bridge.client, which, seed),
    terminate: () => bridge.terminate(),
  };
}

function plantsApi(bridge) {
  return {
    isWorker: false,
    bridge,
    SCENES,
    SPECIES,
    COMPETITION,
    ROOT_MODES,
    FOREST_PRESETS,
    /** Builds a garden scene by slug ("field-oak", "crowded-stand", "birch-seasons", "autumn-maple", "birch-breeze", "storm-sapling", "meadow-gusts", "autumn-fall", "samara-dispersal", "root-taproot", "root-hydrotropism", "root-drought", "root-competition") or numeric code. */
    scene: (which, { species = 0xffffffff, age = 0, seed = 42 } = {}) => {
      const code = typeof which === "number" ? which : (SCENES[which] ?? SCENES["field-oak"]);
      const spCode = typeof species === "string" ? (SPECIES[species] ?? 0xffffffff) : species;
      return new GardenScene(bridge.exports, code, spCode, age, seed);
    },
    /** Builds an individual-based forest gap model by preset slug ("succession", "storm-gap", "plantation") or code. */
    forest: (which = "succession", { seed = 42 } = {}) => {
      const code = typeof which === "number" ? which : (FOREST_PRESETS[which] ?? FOREST_PRESETS.succession);
      return new ForestStand(bridge.exports, code, seed);
    },
  };
}
