// wgpu-caustic-map.js — Replay-only WebGPU compute engine for light-space
// sun caustic photon mapping (`caustic_photons.wgsl`).
//
// Rust decides when to rebuild (emitting `Command::BuildCausticMap` only on a
// new `CausticFrame::revision`) and with what exact light-space frame. This
// module only replays those dispatches against the uploaded WGPT BVH buffers,
// resolves the `rgba16float` transmittance-ratio texture, and measures GPU
// rebuild time via opportunistic `timestamp-query`.

import { parseSceneBinHeader, toUint8Array } from "./webgpu-photo-layout.js";
import {
  CAUSTIC_PARAMS_BYTES,
  createCausticBindGroup,
  createCausticLayoutAndPipelines,
  createCausticTargets,
  createCausticTimestampResources,
  destroyCausticEngineResources,
  encodeCausticPasses,
  f16ToF32,
  packCausticParams,
  readbackCausticRatioRgba,
  startCausticTimestampReadback,
  uploadCausticSlice,
} from "./wgpu-caustic-passes.js";
import { compileValidatedModule } from "./wgpu-restir-gi-layout.js";

export { CAUSTIC_PARAMS_BYTES, f16ToF32, packCausticParams };

/** Default URL of the light-space caustic photon compute WGSL shader. */
export const DEFAULT_CAUSTIC_PHOTONS_WGSL_URL = new URL(
  "./shaders/wgsl/caustic_photons.wgsl",
  import.meta.url,
);

/** Replay-only WebGPU compute engine for light-space sun caustic photon maps. */
export class WebGpuCausticEngine {
  /** Fetches and compiles `caustic_photons.wgsl` and returns a ready engine. */
  static async create(device, options = {}) {
    const fetchImpl = options.fetchImpl ?? globalThis.fetch;
    let code = options.shaderCode;
    if (typeof code !== "string") {
      const url = options.shaderUrl ?? DEFAULT_CAUSTIC_PHOTONS_WGSL_URL;
      const res = await fetchImpl(url);
      if (!res.ok) throw new Error(`Failed to fetch caustic_photons.wgsl: HTTP ${res.status}`);
      code = await res.text();
    }
    const mod = await compileValidatedModule(device, "caustic_photons.wgsl", code);
    return new WebGpuCausticEngine(device, mod);
  }

  constructor(device, module) {
    this.device = device;
    this._pipes = createCausticLayoutAndPipelines(device, module);
    const U = globalThis.GPUBufferUsage;
    this._paramsBuf = device.createBuffer({ size: CAUSTIC_PARAMS_BYTES, usage: U.UNIFORM | U.COPY_DST });
    this._accumBuf = null;
    this._ratioTex = null;
    this._ratioView = null;
    this._resolution = 0;
    this._sceneBufs = null;
    this._sceneCounts = { triCount: 0, bvhNodeCount: 0 };
    this._ownedSceneBufs = [];
    this._bindGroup = null;
    this._bindGroupSceneRef = null;
    this.rebuildCount = 0;
    this.lastRevisionKey = null;
    this.lastRebuildGpuMs = null;
    this.lastRebuildWallMs = null;

    const ts = createCausticTimestampResources(device);
    this.hasTimestampQuery = ts.hasTimestampQuery;
    this._tsQuerySet = ts.querySet;
    this._tsResolveBuf = ts.resolveBuf;
    this._tsReadBuf = ts.readBuf;
    this._tsPending = false;
    this._tsQueued = false;
  }

  get hasScene() { return Boolean(this._sceneBufs && this._sceneCounts.bvhNodeCount > 0); }
  get resolution() { return this._resolution; }
  get ratioTexture() { return this._ratioTex; }
  get ratioView() { return this._ratioView; }

  /** Attaches borrowed `{ bvh, tri, mat }` GPU buffers (e.g. from `giEngine` or `WebGpuPhotoExecutor`). */
  setSceneBuffers(sceneBufs, { triCount = 0, bvhNodeCount = 0 } = {}) {
    if (this._sceneBufs !== sceneBufs) {
      this._bindGroup = null;
      this._bindGroupSceneRef = null;
    }
    this._sceneBufs = sceneBufs;
    this._sceneCounts = { triCount: triCount >>> 0, bvhNodeCount: bvhNodeCount >>> 0 };
  }

  /** Uploads `{ bvh, tri, mat }` sections from a `WGPT` binary scene buffer when no shared buffers exist. */
  uploadTraceScene(sceneBytes) {
    for (const b of this._ownedSceneBufs) {
      try { b.destroy?.(); } catch { /* ignore */ }
    }
    const bytes = toUint8Array(sceneBytes);
    const header = parseSceneBinHeader(bytes);
    const bvh = uploadCausticSlice(this.device, bytes.subarray(header.bvhOff, header.triOff));
    const tri = uploadCausticSlice(this.device, bytes.subarray(header.triOff, header.matOff));
    const mat = uploadCausticSlice(this.device, bytes.subarray(header.matOff, header.lightOff));
    this._ownedSceneBufs = [bvh, tri, mat];
    this.setSceneBuffers({ bvh, tri, mat }, { triCount: header.triCount, bvhNodeCount: header.bvhNodeCount });
    return header;
  }

  _ensureTargets(resolution) {
    const res = Math.max(8, resolution | 0);
    if (this._resolution === res && this._accumBuf && this._ratioTex) return false;
    try { this._accumBuf?.destroy?.(); } catch { /* ignore */ }
    try { this._ratioTex?.destroy?.(); } catch { /* ignore */ }
    const built = createCausticTargets(this.device, res);
    this._accumBuf = built.accumBuf;
    this._ratioTex = built.ratioTex;
    this._ratioView = built.ratioView;
    this._resolution = res;
    this._bindGroup = null;
    return true;
  }

  _ensureBindGroup() {
    if (this._bindGroup && this._bindGroupSceneRef === this._sceneBufs) return this._bindGroup;
    this._bindGroup = createCausticBindGroup(
      this.device, this._pipes.bindGroupLayout, this._paramsBuf, this._sceneBufs, this._accumBuf, this._ratioView,
    );
    this._bindGroupSceneRef = this._sceneBufs;
    return this._bindGroup;
  }

  /** Replay-only dispatch: clears (optional), traces one pass, and resolves the ratio texture. */
  dispatch(encoder, frameParams) {
    if (!this.hasScene || !frameParams) return false;
    const res = Math.max(8, frameParams.resolution | 0);
    const clear = frameParams.clear !== false;
    const passIndex = frameParams.passIndex ?? 0;
    const totalPasses = frameParams.totalPasses ?? (passIndex + 1);
    const seed = frameParams.seed ?? 0;
    this._ensureTargets(res);
    const bg = this._ensureBindGroup();
    this.device.queue.writeBuffer(this._paramsBuf, 0, packCausticParams({
      resolution: res, passIndex, totalPasses, seed,
      triCount: this._sceneCounts.triCount, bvhNodeCount: this._sceneCounts.bvhNodeCount,
      jitter: Boolean(frameParams.jitter ?? (totalPasses > 1 || seed !== 0)),
      frameMat: frameParams.frameMat,
    }));
    const queued = encodeCausticPasses(encoder, this._pipes, bg, res, clear, {
      querySet: this._tsQuerySet, resolveBuf: this._tsResolveBuf, readBuf: this._tsReadBuf,
      pending: this._tsPending, queued: this._tsQueued,
    });
    if (queued) this._tsQueued = true;
    if (clear) {
      this.rebuildCount += 1;
      if (frameParams.revisionKey !== undefined) this.lastRevisionKey = frameParams.revisionKey;
    }
    return true;
  }

  /** Kicks off async GPU timestamp readback after the command encoder is submitted. */
  startTimestampReadback() { startCausticTimestampReadback(this); }

  /** Copies `ratioTexture` back to CPU as RGBA `Float32Array` (`res * res * 4`). */
  readbackRatioRgba() {
    return readbackCausticRatioRgba(this.device, this._ratioTex, this._resolution);
  }

  /** Releases all GPU buffers, textures, and query sets owned by this caustic engine. */
  destroy() {
    destroyCausticEngineResources(this);
  }
}

/** Lazily creates and caches `exec.causticEngine` on a `WebGPUExecutor`. */
export async function ensureExecutorCausticEngine(exec, options = {}) {
  if (!exec.causticEngine) {
    if (!exec.causticEnginePromise) {
      exec.causticEnginePromise = WebGpuCausticEngine.create(exec.device, options).then((eng) => {
        exec.causticEngine = eng;
        return eng;
      });
    }
    await exec.causticEnginePromise;
  }
  syncExecutorCausticSceneBuffers(exec);
  return exec.causticEngine;
}

/** Shares `exec.giEngine`'s already-uploaded WGPT BVH buffers with `exec.causticEngine`. */
export function syncExecutorCausticSceneBuffers(exec) {
  const eng = exec?.causticEngine;
  const giState = exec?.giEngine?._state;
  if (!eng || !giState?.hasScene || !giState.sceneBufs) return false;
  eng.setSceneBuffers(giState.sceneBufs, {
    triCount: giState.header?.triCount ?? 0,
    bvhNodeCount: giState.header?.bvhNodeCount ?? 0,
  });
  return true;
}

/** Returns structured caustic map telemetry for a `WebGPUExecutor`. */
export function getExecutorCausticStats(exec) {
  const eng = exec?.causticEngine;
  return {
    active: Boolean(exec?.causticView && (exec._causticBound ?? true)),
    resolution: eng?.resolution ?? 0,
    rebuildCount: eng?.rebuildCount ?? 0,
    lastRebuildGpuMs: eng?.lastRebuildGpuMs ?? null,
    lastRevisionKey: eng?.lastRevisionKey ?? null,
  };
}
