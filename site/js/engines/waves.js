// waves.js — the browser API for simbiguity's waves engine bridge.
//
//   const { waves } = await loadWaves("./simbiguity_waves_wasm.wasm");
//
// The `Waves` class (strings, pipes and the ripple tank) lives in
// ../simbiguity-waves.js; this module loads and checks the bridge
// (crates/simbiguity-waves-wasm) and hands it out.

import { play, Waves, WavesError } from "../simbiguity-waves.js";
import { bridgeFromExports, loadBridge } from "./bridge.js";
import { EXPORTS } from "./waves.exports.js";

export { EXPORTS, play, WavesError };

/** The export prefix of this bridge. */
export const ENGINE = "waves";

/** The browser API version this module speaks (`waves_abi_version`). */
export const ABI_VERSION = 1;

const SPEC = Object.freeze({ engine: ENGINE, abiVersion: ABI_VERSION, exports: EXPORTS });

/**
 * Fetches, instantiates and checks the waves bridge. Passing `{ worker: true }`
 * runs the spectral ocean bridge inside `sim-worker.js` using ping-pong
 * transferable buffers for commands and dynamic ocean atlas textures.
 * @param {string | URL | BufferSource | WebAssembly.Module} source
 * @param {{ simd?: boolean, worker?: boolean, workerInstance?: object }} [options]
 */
export async function loadWaves(source, options = {}) {
  const bridge = await loadBridge(source, SPEC, { ...options, adapter: "sea" });
  return bridge.isWorker ? workerWavesApi(bridge) : wavesApi(bridge);
}

/** The same API over exports you instantiated yourself. */
export function wavesFromExports(exports) {
  return wavesApi(bridgeFromExports(exports, SPEC));
}

function createWorkerOcean(client, initParams = {}) {
  let latest = null;
  let cachedMeshes = [];
  let cachedFoam = null;
  let cachedFoamMeta = null;
  const foamUploaded = new WeakSet();
  let weatherWind = false;
  let shoreSlope = undefined;
  let shoreZ = undefined;
  let camera = null;
  const ingest = (entry) => {
    if (!entry) return;
    if (Array.isArray(entry.meshes) && entry.meshes.length > 0) cachedMeshes = entry.meshes;
    if (entry.buffers?.foam && entry.buffers.foam.byteLength > 0 && entry.textureMeta?.foamSize > 0) {
      cachedFoam = new Uint8Array(entry.buffers.foam);
      cachedFoamMeta = { id: entry.textureMeta.foamTexId ?? 3, size: entry.textureMeta.foamSize };
    }
    latest = entry;
  };
  let unsub = client.onState(ingest);

  const track = (entry) => {
    ingest(entry);
    return entry;
  };

  const uploadFoamTexture = (exec) => {
    if (!exec || !cachedFoam || !cachedFoamMeta || foamUploaded.has(exec)) return;
    exec.uploadTexture(cachedFoamMeta.id, cachedFoamMeta.size, cachedFoamMeta.size, cachedFoam, false);
    foamUploaded.add(exec);
  };

  return {
    isWorker: true,
    client,
    async init(extra = {}) {
      client.clearState();
      client.resetGpuAssets();
      cachedMeshes = [];
      cachedFoam = null;
      cachedFoamMeta = null;
      return track(await client.cmd("create", {
        ...initParams,
        weatherWind,
        ...(shoreSlope !== undefined ? { shoreSlope, shoreZ } : {}),
        camera,
        ...extra,
      }));
    },
    setWeatherWind(enabled) {
      weatherWind = Boolean(enabled);
    },
    setShore(slope, z = -12.0) {
      shoreSlope = Number(slope) || 0;
      shoreZ = Number.isFinite(Number(z)) ? Number(z) : -12.0;
    },
    setCamera(cam) {
      camera = cam;
      if (latest) client.sendInput({ camera: cam }, { encode: true });
    },
    async setParams(params) {
      return track(await client.cmd("setParams", {
        weatherWind,
        ...(shoreSlope !== undefined ? { shoreSlope, shoreZ } : {}),
        camera,
        ...params,
      }));
    },
    async step(dt, extra = {}) {
      return track(await client.cmd("step", { dt, ...extra }));
    },
    async encodeAsync(width, height, opts = {}) {
      return track(await client.cmd("encode", { width, height, ...opts }));
    },
    uploadMeshes(exec) {
      if (!exec) return;
      for (const m of cachedMeshes) {
        if (typeof exec.hasMesh === "function" && exec.hasMesh(m.id)) continue;
        exec.uploadMesh(m.id, m.vertices, m.indices);
      }
    },
    uploadFoamTexture,
    uploadTextures(exec, entry = latest) {
      if (!exec || !entry?.textureMeta || !entry?.buffers) return;
      const meta = entry.textureMeta;
      const b = entry.buffers;
      if (b.atlas && b.atlas.byteLength > 0) {
        if (meta.isFloatAtlas && b.atlas instanceof Uint16Array && typeof exec.uploadHalfFloatTexture === "function") {
          exec.uploadHalfFloatTexture(meta.atlasTexId, meta.atlasWidth, meta.atlasHeight, b.atlas);
        } else {
          exec.uploadTexture(meta.atlasTexId, meta.atlasWidth, meta.atlasHeight, b.atlas, false);
        }
      }
      if (b.normal && b.normal.byteLength > 0) {
        exec.uploadTexture(meta.normalTexId, meta.detailSize, meta.detailSize, b.normal, false);
      }
      if (b.roughness && b.roughness.byteLength > 0) {
        exec.uploadTexture(meta.roughnessTexId, meta.detailSize, meta.detailSize, b.roughness, false);
      }
      uploadFoamTexture(exec);
    },
    textureIds() {
      const m = latest?.textureMeta;
      return {
        atlasTexId: m?.atlasTexId ?? 0,
        normalTexId: m?.normalTexId ?? 1,
        mrTexId: m?.roughnessTexId ?? 2,
        foamTexId: m?.foamTexId ?? 3,
      };
    },
    encode() { return latest?.commands ?? new Uint32Array(0); },
    windSpeed() { return latest?.readouts?.windSpeed ?? 0; },
    significantHeight() { return latest?.readouts?.significantHeight ?? 0; },
    dominantWavelength() { return latest?.readouts?.dominantWavelength ?? 0; },
    phaseSpeed() { return latest?.readouts?.phaseSpeed ?? 0; },
    buoyHeight() { return latest?.readouts?.buoyHeight ?? 0; },
    buoyTiltDeg() { return latest?.readouts?.buoyTiltDeg ?? 0; },
    foamCoverage() { return latest?.readouts?.foamCoverage ?? 0; },
    heightAt(x, z) { return client.cmd("heightAt", { x, z }).then((r) => r.value); },
    velocityYAt(x, z) { return client.cmd("velocityYAt", { x, z }).then((r) => r.value); },
    setThreads(threads) { return client.cmd("setThreads", { threads }).then((r) => r.threads); },
    fingerprint() { return client.cmd("fingerprint"); },
    threads() { return latest?.threads ?? client.threads ?? 1; },
    startLoop(opts) { return client.startLoop(opts); },
    stopLoop() { return client.stopLoop(); },
    onState(fn) { return client.onState(fn); },
    sample(nowMs, opts) { return client.sample(nowMs, opts); },
    sendInput(input, opts) { client.sendInput(input, opts); },
    latest() { return latest; },
    free() {
      if (unsub) { unsub(); unsub = null; }
      client.clearState();
      client.resetGpuAssets();
      void client.cmd("free").catch(() => {});
    },
  };
}

function workerWavesApi(bridge) {
  return {
    isWorker: true,
    bridge,
    threads: bridge.threads ?? 1,
    isThreaded: Boolean(bridge.isThreaded),
    mtReason: bridge.mtReason ?? null,
    waves: {
      isWorker: true,
      ocean: (opts = {}) => createWorkerOcean(bridge.client, opts),
    },
    terminate: () => bridge.terminate(),
  };
}

function wavesApi(bridge) {
  return {
    isWorker: false,
    bridge,
    threads: 1,
    isThreaded: false,
    mtReason: null,
    waves: new Waves(bridge.exports),
  };
}
