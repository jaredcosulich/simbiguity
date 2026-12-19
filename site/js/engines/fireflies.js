// fireflies.js — browser API for simbiguity's photorealistic 3D firefly meadow bridge.
//
//   const fireflies = await loadFireflies("./simbiguity_fireflies_wasm.wasm");
//   const scene = fireflies.scene("dusk"); // dusk, waves, torch, wall

import { FirefliesScene, NIGHT_PRESETS, PRESETS } from "../fireflies-bridge.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./fireflies.exports.js";

export { EXPORTS };

/** The export prefix of this bridge. */
export const ENGINE = "fireflies";

/** The browser API version this module speaks (`fireflies_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the 3D firefly meadow bridge. Passing
 * `{ worker: true }` runs stepping and frame encoding inside `sim-worker.js`
 * using ping-pong transferable buffers.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean, worker?: boolean, workerInstance?: object }} [options]
 */
export async function loadFireflies(source, options = {}) {
  const bridge = await loadBridge(source, SPEC, { ...options, adapter: "fireflies" });
  return bridge.isWorker ? workerFirefliesApi(bridge) : firefliesApi(bridge);
}

/** The same API over exports you instantiated yourself. */
export function firefliesFromExports(exports) {
  return firefliesApi(bridgeFromExports(exports, SPEC));
}

function createWorkerFirefliesScene(client, scene, seed) {
  let latest = null;
  let unsub = client.onState((entry) => {
    if (entry && entry.readouts) latest = entry;
  });
  const track = (snap) => {
    if (snap && snap.readouts) latest = snap;
    return snap;
  };
  return {
    isWorker: true,
    client,
    async init(opts = {}) {
      client.clearState();
      client.resetGpuAssets();
      return track(await client.cmd("create", { scene, seed, ...opts }));
    },
    async advance(seconds, opts = {}) {
      return track(await client.cmd("advance", { seconds, ...opts }));
    },
    async setControls(controls, opts = {}) {
      return track(await client.cmd("setControls", { controls, ...opts }));
    },
    async torchPulse(strength = 0.14, opts = {}) {
      return track(await client.cmd("torchPulse", { strength, ...opts }));
    },
    async pickTorch(px, py, width, height) {
      const res = await client.cmd("pickTorch", { px, py, width, height });
      return Boolean(res?.hit);
    },
    orbit(dYaw, dPitch, opts = {}) {
      client.sendInput({ dYaw, dPitch, ...opts }, { encode: true });
    },
    zoom(factor, opts = {}) {
      client.sendInput({ zoomFactor: factor, ...opts }, { encode: true });
    },
    async encode(width, height) {
      return track(await client.cmd("encode", { width, height }));
    },
    async fingerprint() {
      const res = await client.cmd("fingerprint");
      return res?.fingerprint ?? 0n;
    },
    sendInput(input, opts) { client.sendInput(input, opts); },
    startLoop(opts) { return client.startLoop(opts); },
    stopLoop() { return client.stopLoop(); },
    onState(fn) { return client.onState(fn); },
    sample(nowMs, opts) { return client.sample(nowMs, opts); },
    flushGpuAssets(exec) { return client.flushGpuAssets(exec); },
    frame() { return latest?.commands ?? new Uint32Array(0); },
    readouts() { return latest?.readouts ?? null; },
    free() {
      if (unsub) { unsub(); unsub = null; }
      client.clearState();
      client.resetGpuAssets();
      void client.cmd("free").catch(() => {});
    },
  };
}

function workerFirefliesApi(bridge) {
  return {
    isWorker: true,
    bridge,
    PRESETS,
    NIGHT_PRESETS,
    scene: (which, seed = 0) => createWorkerFirefliesScene(bridge.client, which, seed),
    terminate: () => bridge.terminate(),
  };
}

function firefliesApi(bridge) {
  return {
    isWorker: false,
    bridge,
    PRESETS,
    NIGHT_PRESETS,
    /** Builds a 3D firefly meadow scene by preset slug or numeric code. */
    scene: (which, seed = 0) => {
      const code = typeof which === "number" ? which : (PRESETS[which] ?? PRESETS.dusk);
      return new FirefliesScene(bridge.exports, code, seed);
    },
  };
}
