// room-worker.js — Off-main-thread module Web Worker owning the Flagship
// Period Room WASM handle (`Flagship`), building the room, baking probes
// lazily, packing/refitting the WebGPU BVH (`WGPT`/`WGRF`), and encoding
// draw-command buffers with zero-copy transferable responses.

import { loadRender } from "../../js/engines/render.js";
import { applyLightMixing } from "./baked.js";
import { advanceInitialAdaptation } from "./loop.js";
import { advanceInitialCurtain, applyInitialCameraPose } from "./scene-assets.js";

/** Collects unique transferable `ArrayBuffer`s from a worker reply payload. */
export function collectRoomTransfers(result) {
  const seen = new Set();
  const addBuf = (typedOrBuf) => {
    if (!typedOrBuf) return;
    const buf = typedOrBuf instanceof ArrayBuffer ? typedOrBuf : typedOrBuf.buffer;
    if (buf instanceof ArrayBuffer && buf.byteLength > 0) seen.add(buf);
  };
  if (!result || typeof result !== "object") return [];
  if (Array.isArray(result.meshes)) {
    for (const m of result.meshes) {
      addBuf(m.vertices);
      addBuf(m.indices);
      addBuf(m.surface);
      addBuf(m.lightmapUvs);
      addBuf(m.wear);
    }
  }
  if (Array.isArray(result.wears)) {
    for (const w of result.wears) addBuf(w.wear);
  }
  if (Array.isArray(result.textures)) {
    for (const t of result.textures) addBuf(t.pixels);
  }
  addBuf(result.tracePack);
  addBuf(result.commands);
  addBuf(result.textureNeeds);
  addBuf(result.acousticLayout);
  addBuf(result.bytes);
  addBuf(result.floats);
  addBuf(result.pixels);
  addBuf(result.causticCpu?.floats);
  return [...seen];
}

function normalizeBytes(data) {
  if (!data) return null;
  if (data instanceof Uint8Array) return data;
  if (ArrayBuffer.isView(data)) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
  if (data instanceof ArrayBuffer) return new Uint8Array(data);
  return null;
}

function installModelsIntoView(view, state, scannedModels) {
  if (state?.mode !== "room" || !Array.isArray(scannedModels)) return;
  for (const [id, raw] of scannedModels) {
    const bytes = normalizeBytes(raw);
    if (bytes && bytes.byteLength > 0) view.loadModel(id, bytes);
  }
}

function applyBakeAndMixing(view, state, bakeBytes) {
  const bytes = normalizeBytes(bakeBytes);
  if (
    state?.mode === "room" &&
    state.baked &&
    (state.preset === "noon" || state.preset === "lamplight") &&
    bytes &&
    bytes.byteLength > 0
  ) {
    view.loadBake(bytes);
    view.setBakeEnabled(true);
  } else {
    view.setBakeEnabled(false);
  }
  applyLightMixing(view, state);
}

async function handleWorkerInit(ctx, msg) {
  const tBuild0 = ctx.nowMs();
  const mod = await ctx.ensureRender(msg.wasmUrl, msg.simd, msg.wasmModule);
  if (ctx.view) {
    ctx.view.free();
    ctx.view = null;
  }
  if (Array.isArray(msg.scannedModels)) {
    ctx.scannedModels = msg.scannedModels.map(([id, raw]) => [id, normalizeBytes(raw)]);
  }
  const nextState = { ...msg.state };
  const view = new mod.Flagship({ ...nextState, probes: msg.probes ?? "eager" });
  ctx.view = view;
  installModelsIntoView(view, nextState, ctx.scannedModels);
  if (msg.tier !== null && msg.tier !== undefined) {
    view.setTier(msg.tier);
  }
  if (msg.lockedScale !== null && msg.lockedScale !== undefined) {
    view.setRenderScale(msg.lockedScale);
  }
  advanceInitialCurtain(view, nextState);
  if (msg.pose) applyInitialCameraPose(view, nextState, msg.pose);
  advanceInitialAdaptation(view, nextState);
  applyBakeAndMixing(view, nextState, msg.bakeBytes);
  if (
    nextState.age != null &&
    nextState.use != null &&
    (Math.abs(nextState.age - 40) >= 0.5 || Math.abs(nextState.use - 0.5) > 1e-3)
  ) {
    view.setLivedIn?.(nextState.age, nextState.use);
  }
  view.setSurfaceDetail(msg.surfaceDetail !== false);
  ctx.gpuDriven = Boolean(msg.gpuDriven);
  view.setGpuDriven?.(ctx.gpuDriven);
  return {
    meshes: view.meshes(),
    textures: view.textures(),
    textureBindings: view.textureBindings(),
    tracePack: msg.wantTracePack ? view.packTraceScene() : null,
    readouts: view.readouts(),
    preset: nextState.preset,
    buildMs: ctx.nowMs() - tBuild0,
  };
}

async function handleWorkerRebuild(ctx, msg) {
  const mod = await ctx.ensureRender(msg.wasmUrl ?? ctx.wasmUrl, msg.simd ?? ctx.simd, msg.wasmModule);
  const state = { ...msg.state };
  const presetOnly = Boolean(msg.presetOnly && ctx.view);
  if (presetOnly) {
    ctx.view.setPreset(state.preset);
  } else {
    ctx.view?.free();
    ctx.view = new mod.Flagship({ ...state, probes: msg.probes ?? "eager" });
    installModelsIntoView(ctx.view, state, ctx.scannedModels);
    if (msg.tier !== null && msg.tier !== undefined) {
      ctx.view.setTier(msg.tier);
    }
    ctx.view.setSurfaceDetail(msg.surfaceDetail !== false);
  }
  const v = ctx.view;
  if (msg.gpuDriven !== undefined) ctx.gpuDriven = Boolean(msg.gpuDriven);
  v.setGpuDriven?.(Boolean(ctx.gpuDriven));
  applyBakeAndMixing(v, state, msg.bakeBytes);
  if (
    state.age != null &&
    state.use != null &&
    (Math.abs(state.age - 40) >= 0.5 || Math.abs(state.use - 0.5) > 1e-3)
  ) {
    v.setLivedIn?.(state.age, state.use);
  }
  const tracePack = msg.wantTracePack
    ? (msg.traceMode === "refit" ? v.refitTraceScene() : v.packTraceScene())
    : null;
  return {
    meshes: v.meshes(),
    textures: presetOnly ? null : v.textures(),
    textureBindings: presetOnly ? null : v.textureBindings(),
    tracePack,
    readouts: v.readouts(),
  };
}

function dispatchWorkerViewOp(v, msg, nowMs) {
  switch (msg.op) {
    case "bakeProbes":
      v.bakeProbes();
      return { readouts: v.readouts() };
    case "readouts":
      return { readouts: v.readouts() };
    case "setBaked":
      applyBakeAndMixing(v, msg.state, msg.bakeBytes);
      return { meshes: v.meshes(), readouts: v.readouts() };
    case "reset":
      v.reset();
      if (msg.state) applyBakeAndMixing(v, msg.state, msg.bakeBytes);
      return { meshes: v.meshes(), readouts: v.readouts() };
    case "frame": {
      const t0 = nowMs();
      const commands = v.frame(msg.width, msg.height);
      const textureNeeds = typeof v.textureNeeds === "function" ? v.textureNeeds() : null;
      return { commands, readouts: v.readouts(), textureNeeds, encodeMs: nowMs() - t0 };
    }
    case "setTextureBudget":
      if (typeof v.setTextureBudget === "function") {
        v.setTextureBudget(msg.bytes, msg.bytesPerTexelX4);
      }
      return null;
    case "step": {
      const t0 = nowMs();
      v.step(msg.forward, msg.strafe, msg.dt);
      return { stepMs: nowMs() - t0 };
    }
    case "stepExposure":
      v.stepExposure(msg.dt);
      return { readouts: v.readouts() };
    case "look":
      v.look(msg.dYaw, msg.dPitch);
      return null;
    case "setPose":
      v.setPose(msg.x, msg.y, msg.z, msg.yawRad, msg.pitchRad);
      return null;
    case "reportFrameMs":
      v.reportFrameMs(msg.ms);
      return null;
    case "setSurfaceDetail":
      v.setSurfaceDetail(Boolean(msg.enabled));
      return null;
    case "setGpuDriven":
      v.setGpuDriven?.(Boolean(msg.enabled));
      return null;
    case "setAirEnabled":
      v.setAirEnabled?.(Boolean(msg.enabled));
      return null;
    case "invalidateSegments":
      v.invalidateSegments?.();
      return null;
    case "setTier":
      v.setTier(msg.tier);
      return { readouts: v.readouts() };
    case "setLightScales":
      v.setLightScales(...msg.args);
      return null;
    case "setCarriedBox":
      v.setCarriedBox(msg.t);
      return null;
    case "setLivedIn":
      v.setLivedIn?.(msg.age, msg.use);
      return { wears: v.meshWears?.() ?? [] };
    case "meshWears":
      return { wears: v.meshWears?.() ?? [] };
    case "setEv100":
      v.setEv100(msg.ev100);
      return null;
    case "loadBake": {
      const bytes = normalizeBytes(msg.bytes);
      if (bytes) v.loadBake(bytes);
      return null;
    }
    case "setBakeEnabled":
      v.setBakeEnabled(Boolean(msg.enabled));
      return null;
    case "meshes":
      return { meshes: v.meshes() };
    case "textures":
      return { textures: v.textures() };
    case "acousticLayout":
      return { acousticLayout: v.acousticLayout() };
    case "packTraceScene":
      return { bytes: v.packTraceScene() };
    case "refitTraceScene":
      return { bytes: v.refitTraceScene() };
    case "traceCamera":
      return { floats: v.traceCamera(msg.width, msg.height) };
    case "photoBegin":
      v.photoBegin(msg.width, msg.height);
      return null;
    case "photoStep":
      return { tiles: v.photoStep(msg.budgetMs), progress: v.photoProgress() };
    case "photoProgress":
      return { progress: v.photoProgress() };
    case "photoPixels":
      return { pixels: v.photoPixels() };
    case "photoStill":
      return { phase: v.photoStill() };
    case "photoNoise":
      return {
        noise: v.photoNoise(
          msg.half instanceof Float32Array ? msg.half : new Float32Array(msg.half),
          msg.full instanceof Float32Array ? msg.full : new Float32Array(msg.full),
          msg.width,
          msg.height,
        ),
      };
    case "photoConfig":
      return { noiseTarget: v.photoNoiseTarget(), maxSpp: v.photoMaxSpp() };
    case "causticMapCpu":
      return { causticCpu: v.causticMapCpu(msg.resolution ?? 256) };
    default:
      throw new Error(`Unknown flagship room worker op: ${String(msg.op)}`);
  }
}

/**
 * Creates a stateful message handler for `room-worker.js`, injectable with a
 * custom `loadRenderImpl` for pure Node unit tests.
 */
export function createRoomWorkerHandler({ loadRenderImpl = loadRender, nowMs = () => performance.now() } = {}) {
  const ctx = {
    wasmUrl: null,
    simd: null,
    modPromise: null,
    scannedModels: [],
    view: null,
    nowMs,
    ensureRender(wasmUrl, simd, wasmModule = null) {
      if (ctx.modPromise && ctx.wasmUrl === wasmUrl && ctx.simd === simd) {
        return ctx.modPromise;
      }
      ctx.wasmUrl = wasmUrl;
      ctx.simd = simd;
      const source = wasmModule instanceof WebAssembly.Module ? wasmModule : wasmUrl;
      ctx.modPromise = loadRenderImpl(source, simd === undefined ? {} : { simd });
      return ctx.modPromise;
    },
  };

  return async function handleMessage(msg) {
    const op = msg?.op;
    if (op === "preload") {
      await ctx.ensureRender(msg.wasmUrl, msg.simd, msg.wasmModule);
      return { ready: true };
    }
    if (op === "classifyTier") {
      const mod = await ctx.ensureRender(msg.wasmUrl ?? ctx.wasmUrl, msg.simd ?? ctx.simd);
      const code = mod.tierClassify(
        msg.probeMs,
        msg.software,
        msg.maxTextureDim,
        msg.coarsePointer,
        msg.physicalPixels,
      );
      return { code };
    }
    if (op === "init") return handleWorkerInit(ctx, msg);
    if (op === "rebuild") return handleWorkerRebuild(ctx, msg);
    if (op === "free") {
      ctx.view?.free();
      ctx.view = null;
      return null;
    }
    if (!ctx.view) throw new Error("flagship room worker view is not initialized");
    return dispatchWorkerViewOp(ctx.view, msg, nowMs);
  };
}

if (typeof self !== "undefined" && typeof self.postMessage === "function" && typeof document === "undefined") {
  const handle = createRoomWorkerHandler();
  // Serialize messages FIFO so async `preload`/`init` completes before any subsequent op.
  let queue = Promise.resolve();
  self.addEventListener("message", (ev) => {
    const msg = ev.data || {};
    queue = queue.then(async () => {
      try {
        const result = await handle(msg);
        if (msg.id != null) {
          const transfer = collectRoomTransfers(result);
          self.postMessage({ id: msg.id, ok: true, result }, transfer);
        }
      } catch (err) {
        if (msg.id != null) {
          self.postMessage({ id: msg.id, ok: false, error: String(err?.message || err) });
        }
      }
    });
  });
}
